//! The second line: closes a page session when its Space, lease or clock ends it.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::Owner;
use tokio_util::sync::CancellationToken;

use super::registry::ExternalViewers;
use super::session::Session;
use crate::daemon::Hub;
use crate::daemon::hub::ViewerSpace;

const SESSION_LIFETIME: Duration = Duration::from_secs(12 * 60 * 60);

/// Starts one watcher for a newly installed page session.
pub(crate) fn spawn_watch(
    hub: Arc<Hub>,
    viewers: Arc<ExternalViewers>,
    session: Arc<Session>,
    shutdown: CancellationToken,
) {
    tokio::spawn(async move { watch(hub, viewers, session, shutdown).await });
}

async fn watch(
    hub: Arc<Hub>,
    viewers: Arc<ExternalViewers>,
    session: Arc<Session>,
    shutdown: CancellationToken,
) {
    let deadline = tokio::time::Instant::now() + SESSION_LIFETIME;
    let mut version = hub.version();
    loop {
        if !session.live() {
            return;
        }
        if !matches!(hub.viewer_space_status(session.space), ViewerSpace::Running) {
            viewers.close_session(&session).await;
            return;
        }
        if session.human && hub.lease_now(session.space) != Some((Owner::Human, session.epoch)) {
            viewers.close_session(&session).await;
            return;
        }
        tokio::select! {
            biased;
            _ = session.cut.cancelled() => return,
            _ = shutdown.cancelled() => {
                viewers.close_session(&session).await;
                return;
            }
            _ = tokio::time::sleep_until(deadline) => {
                viewers.close_session(&session).await;
                return;
            }
            changed = hub.changed(version) => {
                version = changed;
            }
        }
    }
}
