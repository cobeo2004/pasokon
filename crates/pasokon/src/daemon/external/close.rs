//! Closing page sessions, sending CloseMedia for their media and barring a Space.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use cua_spacesd_client::pb;
use pasokon_core::SpaceId;
use tokio::time::Instant;

use super::registry::ExternalViewers;
use super::session::Session;

const IDLE_WAIT: Duration = Duration::from_secs(1);
const CLOSE_WAIT: Duration = Duration::from_secs(1);
const BACKGROUND_WAIT: Duration = Duration::from_secs(5);

/// A barred Space: dropping it lets new external pages open again.
pub(crate) struct Bar {
    viewers: Arc<ExternalViewers>,
    space: SpaceId,
}

impl Drop for Bar {
    fn drop(&mut self) {
        self.viewers.end_close(self.space);
    }
}

impl ExternalViewers {
    /// Bars a Space, cuts its pages off and closes their media.
    pub(crate) async fn close(self: &Arc<Self>, space: SpaceId) -> Bar {
        let (sessions, others) = self.begin_close(space);
        let bar = Bar {
            viewers: Arc::clone(self),
            space,
        };
        let others =
            futures_util::future::join_all(others.iter().map(|session| session.closed.cancelled()));
        let (_, _) = tokio::join!(
            finish_sessions(self, sessions),
            tokio::time::timeout(IDLE_WAIT + CLOSE_WAIT, others),
        );
        bar
    }

    /// Closes one session from its watch task or eviction.
    pub(crate) async fn close_session(self: &Arc<Self>, target: &Arc<Session>) {
        let Some(session) = self.remove_session(target) else {
            return;
        };
        session.cut.cancel();
        finish_sessions(self, vec![session]).await;
    }

    /// Finishes closing a session that the registry already took out.
    pub(crate) async fn finish_removed(self: &Arc<Self>, session: Arc<Session>) {
        finish_sessions(self, vec![session]).await;
    }
}

/// Waits for live work, closes media sessions and marks a controlled Space for reset.
pub(super) async fn finish_sessions(viewers: &Arc<ExternalViewers>, sessions: Vec<Arc<Session>>) {
    if sessions.is_empty() {
        return;
    }
    let space = sessions[0].space;
    let had_control = sessions.iter().any(|session| session.human);
    let deadline = Instant::now() + IDLE_WAIT;
    let waits = sessions.iter().map(|session| session.wait_idle(deadline));
    let _ = tokio::time::timeout_at(deadline, futures_util::future::join_all(waits)).await;
    let mut items = Vec::new();
    for session in &sessions {
        for id in session.take_media() {
            items.push((session.client().clone(), id));
        }
    }
    close_all_media(items).await;
    if had_control {
        viewers.require_reset(space);
    }
    viewers.closing_done(&sessions);
}

/// Sends one CloseMedia within a short wait; returns true when the Space answered.
pub(crate) async fn close_media_at_once(client: &SpacesdClient, id: &str) {
    let _ = tokio::time::timeout(
        CLOSE_WAIT,
        close_media_request(client.clone(), id.to_string()),
    )
    .await;
}

/// Starts one CloseMedia in the background.
pub(crate) fn spawn_close_media(client: SpacesdClient, id: String) {
    tokio::spawn(async move {
        let _ = tokio::time::timeout(BACKGROUND_WAIT, close_media_request(client, id)).await;
    });
}

/// Closes the media session of a socket that ended. Its id stays known until the
/// Space has answered, so a hand back meanwhile still waits for it.
pub(crate) fn spawn_close_left_media(session: Arc<Session>, id: String) {
    session.drop_ticket(&id);
    tokio::spawn(async move {
        let close = close_media_request(session.client().clone(), id.clone());
        if matches!(tokio::time::timeout(BACKGROUND_WAIT, close).await, Ok(true)) {
            session.remove_media(&id);
        }
    });
}

async fn close_all_media(items: Vec<(SpacesdClient, String)>) {
    let mut handles = Vec::with_capacity(items.len());
    for (client, id) in items {
        handles.push(tokio::spawn(async move {
            let _ = tokio::time::timeout(BACKGROUND_WAIT, close_media_request(client, id)).await;
        }));
    }
    let _ = tokio::time::timeout(CLOSE_WAIT, futures_util::future::join_all(handles)).await;
}

async fn close_media_request(client: SpacesdClient, id: String) -> bool {
    let mut stream = client.stream();
    stream
        .close_media(pb::CloseMediaRequest {
            media_session_id: id,
        })
        .await
        .is_ok()
}
