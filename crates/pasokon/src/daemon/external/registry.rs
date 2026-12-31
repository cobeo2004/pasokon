//! The one registry of external viewer nonces, sessions and barred Spaces.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use pasokon_core::{Owner, SpaceId};

use super::nonces::{Nonce, Nonces};
use super::page::{PINNED_HASHES, PageFiles};
use super::session::Session;
use crate::daemon::Hub;
use crate::daemon::auth::Token;
use crate::daemon::desktop::Connections;
use crate::daemon::hub::ViewerSpace;

const MAX_SESSIONS: usize = 8;

struct Inner {
    nonces: Nonces,
    sessions: VecDeque<Arc<Session>>,
    /// Sessions already taken out whose closing has not finished.
    closing: Vec<Arc<Session>>,
    bars: BTreeMap<SpaceId, usize>,
}

/// Why a new page session was refused by the registry.
pub(crate) struct InstallRefused;

/// The daemon's single external viewer registry, owned by `Connections`.
pub(crate) struct ExternalViewers {
    inner: Mutex<Inner>,
    pub(super) pages: Mutex<Option<Arc<PageFiles>>>,
    pub(super) page_load: tokio::sync::Mutex<()>,
    expected_hashes: Mutex<[String; 5]>,
    connections: Weak<Connections>,
}

impl ExternalViewers {
    pub(crate) fn new(connections: Weak<Connections>) -> Self {
        Self {
            inner: Mutex::new(Inner {
                nonces: Nonces::new(),
                sessions: VecDeque::new(),
                closing: Vec::new(),
                bars: BTreeMap::new(),
            }),
            pages: Mutex::new(None),
            page_load: tokio::sync::Mutex::new(()),
            expected_hashes: Mutex::new(PINNED_HASHES.map(str::to_string)),
            connections,
        }
    }

    pub(super) fn expected_hashes(&self) -> [String; 5] {
        match self.expected_hashes.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    #[cfg(feature = "testing")]
    pub(crate) fn set_expected_hashes(&self, hashes: [String; 5]) {
        match self.expected_hashes.lock() {
            Ok(mut guard) => *guard = hashes,
            Err(poisoned) => *poisoned.into_inner() = hashes,
        }
    }

    pub(crate) fn add_nonce(&self, nonce: Nonce) {
        self.lock().nonces.push(nonce);
    }

    /// Makes a new 60-second nonce for a Space at its current lease.
    pub(crate) fn create_nonce(
        &self,
        space: SpaceId,
        epoch: u64,
        expires_at: u64,
    ) -> Result<String, pasokon_core::CoreError> {
        let token = Token::generate()?;
        let text = token.as_str().to_string();
        self.add_nonce(Nonce {
            token,
            space,
            epoch,
            expires_at,
        });
        Ok(text)
    }

    pub(crate) fn take_nonce(&self, candidate: &str) -> Option<Nonce> {
        self.lock().nonces.take(candidate)
    }

    pub(crate) fn find_session(&self, sid: &str) -> Option<Arc<Session>> {
        let inner = self.lock();
        inner
            .sessions
            .iter()
            .find(|session| session.sid_matches(sid))
            .cloned()
    }

    /// Installs a session unless the Space is barred, the lease moved or it stopped.
    pub(crate) fn install(
        &self,
        session: Arc<Session>,
        hub: &Hub,
        owner: Owner,
        epoch: u64,
    ) -> Result<Option<Arc<Session>>, InstallRefused> {
        let mut inner = self.lock();
        if inner.bars.contains_key(&session.space) {
            return Err(InstallRefused);
        }
        if hub.lease_now(session.space) != Some((owner, epoch)) {
            return Err(InstallRefused);
        }
        if !matches!(hub.viewer_space_status(session.space), ViewerSpace::Running) {
            return Err(InstallRefused);
        }
        let mut evicted = None;
        while inner.sessions.len() >= MAX_SESSIONS {
            if let Some(old) = inner.sessions.pop_front() {
                old.cut.cancel();
                inner.closing.push(Arc::clone(&old));
                evicted = Some(old);
            }
        }
        inner.sessions.push_back(session);
        Ok(evicted)
    }

    /// Removes one session by identity for the watch task.
    pub(super) fn remove_session(&self, target: &Arc<Session>) -> Option<Arc<Session>> {
        let mut inner = self.lock();
        let index = inner
            .sessions
            .iter()
            .position(|session| Arc::ptr_eq(session, target))?;
        let session = inner.sessions.remove(index)?;
        inner.closing.push(Arc::clone(&session));
        Some(session)
    }

    /// Bars a Space and takes its nonces and sessions out together. The second
    /// list holds its sessions that something else is already closing.
    pub(super) fn begin_close(&self, space: SpaceId) -> (Vec<Arc<Session>>, Vec<Arc<Session>>) {
        let mut inner = self.lock();
        let count = inner.bars.entry(space).or_insert(0);
        *count = count.saturating_add(1);
        inner.nonces.take_space(space);
        let others = inner
            .closing
            .iter()
            .filter(|session| session.space == space)
            .cloned()
            .collect();
        let mut taken = Vec::new();
        let mut keep = VecDeque::with_capacity(inner.sessions.len());
        while let Some(session) = inner.sessions.pop_front() {
            if session.space == space {
                session.cut.cancel();
                taken.push(session);
            } else {
                keep.push_back(session);
            }
        }
        inner.sessions = keep;
        inner.closing.extend(taken.iter().cloned());
        (taken, others)
    }

    /// Forgets sessions whose closing has finished and wakes whoever waits for it.
    pub(super) fn closing_done(&self, sessions: &[Arc<Session>]) {
        self.lock()
            .closing
            .retain(|entry| !sessions.iter().any(|done| Arc::ptr_eq(entry, done)));
        for session in sessions {
            session.closed.cancel();
        }
    }

    pub(super) fn end_close(&self, space: SpaceId) {
        let mut inner = self.lock();
        if let Some(count) = inner.bars.get_mut(&space) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                inner.bars.remove(&space);
            }
        }
    }

    pub(super) fn require_reset(&self, space: SpaceId) {
        if let Some(connections) = self.connections.upgrade() {
            connections.require_reset(space);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}
