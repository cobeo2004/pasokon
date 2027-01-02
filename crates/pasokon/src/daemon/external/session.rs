//! One open external viewer page: its keys, media sessions and live work.

use cua_spacesd_client::SpacesdClient;
use pasokon_core::{Private, SpaceId};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use subtle::ConstantTimeEq;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::daemon::auth::Token;

const MAX_MEDIA: usize = 16;
const MAX_SOCKETS: usize = 4;

struct MediaSession {
    id: String,
    ticket: Option<Private>,
}

/// One page session. Its fields hold secrets and never format them.
pub(crate) struct Session {
    sid: Token,
    key: Token,
    pub(crate) space: SpaceId,
    pub(crate) epoch: u64,
    pub(crate) human: bool,
    cua_ticket: Private,
    client: SpacesdClient,
    pub(crate) cut: CancellationToken,
    /// Fires when the session's closing has finished.
    pub(super) closed: CancellationToken,
    media: Mutex<VecDeque<MediaSession>>,
    sockets: AtomicUsize,
    active: AtomicUsize,
    idle: Notify,
}

impl Session {
    pub(crate) fn new(
        sid: Token,
        key: Token,
        space: SpaceId,
        epoch: u64,
        human: bool,
        cua_ticket: String,
        client: SpacesdClient,
    ) -> Self {
        Self {
            sid,
            key,
            space,
            epoch,
            human,
            cua_ticket: Private::new(cua_ticket),
            client,
            cut: CancellationToken::new(),
            closed: CancellationToken::new(),
            media: Mutex::new(VecDeque::new()),
            sockets: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            idle: Notify::new(),
        }
    }

    pub(crate) fn sid(&self) -> &Token {
        &self.sid
    }

    pub(crate) fn key(&self) -> &Token {
        &self.key
    }

    pub(crate) fn sid_matches(&self, candidate: &str) -> bool {
        self.sid.matches(candidate.as_bytes())
    }

    pub(crate) fn key_matches(&self, candidate: &[u8]) -> bool {
        self.key.matches(candidate)
    }

    pub(crate) fn cua_ticket(&self) -> &str {
        self.cua_ticket.expose()
    }

    pub(crate) fn client(&self) -> &SpacesdClient {
        &self.client
    }

    pub(crate) fn live(&self) -> bool {
        !self.cut.is_cancelled()
    }

    /// Counts one call until the returned guard drops.
    pub(crate) fn begin_call(self: &Arc<Self>) -> Option<ActiveGuard> {
        if !self.live() {
            return None;
        }
        self.active.fetch_add(1, Ordering::SeqCst);
        if !self.live() {
            self.finish_active();
            return None;
        }
        Some(ActiveGuard {
            session: Arc::clone(self),
        })
    }

    /// Counts one open socket, refusing a fifth on the same page.
    pub(crate) fn begin_socket(self: &Arc<Self>) -> Option<SocketGuard> {
        if !self.live() {
            return None;
        }
        let mut current = self.sockets.load(Ordering::SeqCst);
        loop {
            if current >= MAX_SOCKETS {
                return None;
            }
            match self.sockets.compare_exchange(
                current,
                current + 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
        self.active.fetch_add(1, Ordering::SeqCst);
        if !self.live() {
            self.sockets.fetch_sub(1, Ordering::SeqCst);
            self.finish_active();
            return None;
        }
        Some(SocketGuard {
            session: Arc::clone(self),
        })
    }

    fn finish_active(&self) {
        if self.active.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.idle.notify_waiters();
        }
    }

    /// Remembers a media session, returning the oldest id pushed out at 16.
    pub(crate) fn add_media(&self, id: String, ticket: String) -> Option<String> {
        let mut media = self.lock_media();
        let mut evicted = None;
        if media.len() >= MAX_MEDIA {
            evicted = media.pop_front().map(|old| old.id);
        }
        media.push_back(MediaSession {
            id,
            ticket: Some(Private::new(ticket)),
        });
        evicted
    }

    /// Returns the id of the media session a socket ticket belongs to.
    pub(crate) fn media_of_ticket(&self, candidate: &str) -> Option<String> {
        let media = self.lock_media();
        media
            .iter()
            .find(|entry| {
                entry.ticket.as_ref().is_some_and(|ticket| {
                    bool::from(ticket.expose().as_bytes().ct_eq(candidate.as_bytes()))
                })
            })
            .map(|entry| entry.id.clone())
    }

    pub(crate) fn has_media(&self, id: &str) -> bool {
        let media = self.lock_media();
        media
            .iter()
            .any(|entry| bool::from(entry.id.as_bytes().ct_eq(id.as_bytes())))
    }

    /// Forgets a media session's socket ticket while keeping its id for closing.
    pub(crate) fn drop_ticket(&self, id: &str) {
        let mut media = self.lock_media();
        if let Some(entry) = media
            .iter_mut()
            .find(|entry| bool::from(entry.id.as_bytes().ct_eq(id.as_bytes())))
        {
            entry.ticket = None;
        }
    }

    /// Removes one media session by id, saying whether it was still there.
    pub(crate) fn remove_media(&self, id: &str) -> bool {
        let mut media = self.lock_media();
        let Some(index) = media
            .iter()
            .position(|entry| bool::from(entry.id.as_bytes().ct_eq(id.as_bytes())))
        else {
            return false;
        };
        media.remove(index);
        true
    }

    /// Takes every media session id out for closing.
    pub(crate) fn take_media(&self) -> Vec<String> {
        let mut media = self.lock_media();
        media.drain(..).map(|entry| entry.id).collect()
    }

    pub(crate) fn active_count(&self) -> usize {
        self.active.load(Ordering::SeqCst)
    }

    /// Waits until every call and socket has ended, or the deadline passes.
    pub(crate) async fn wait_idle(&self, deadline: Instant) -> bool {
        loop {
            if self.active_count() == 0 {
                return true;
            }
            let notified = self.idle.notified();
            if self.active_count() == 0 {
                return true;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return self.active_count() == 0;
            }
        }
    }

    fn lock_media(&self) -> MutexGuard<'_, VecDeque<MediaSession>> {
        match self.media.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// One call in flight for a session.
pub(crate) struct ActiveGuard {
    session: Arc<Session>,
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.session.finish_active();
    }
}

/// One open WebSocket for a session.
pub(crate) struct SocketGuard {
    session: Arc<Session>,
}

impl Drop for SocketGuard {
    fn drop(&mut self) {
        self.session.sockets.fetch_sub(1, Ordering::SeqCst);
        self.session.finish_active();
    }
}
