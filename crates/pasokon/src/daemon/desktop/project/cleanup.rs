//! Removing a stage folder in the background after a cancel or error.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::SpaceId;
use tokio_util::sync::CancellationToken;

use super::guest::Guest;
use crate::daemon::desktop::Connections;
use crate::daemon::desktop::command::stop_handle;
use crate::daemon::desktop::connection::Connection;

pub(crate) struct StageGuard {
    stage: String,
    connections: Arc<Connections>,
    id: SpaceId,
    armed: bool,
}

impl StageGuard {
    pub(crate) fn new(stage: &str, connection: &Connection, id: SpaceId) -> Self {
        Self {
            stage: stage.to_string(),
            connections: Arc::clone(connection.connections()),
            id,
            armed: true,
        }
    }

    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for StageGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let stage = std::mem::take(&mut self.stage);
        let connections = Arc::clone(&self.connections);
        let id = self.id;
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        handle.spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), async {
                let Ok(connection) = connections.acquire(id).await else {
                    return;
                };
                let stop = stop_handle();
                let never = CancellationToken::new();
                let guest = Guest::new(&connection, stop, &never, false);
                let _ = guest.cleanup(&stage).await;
            })
            .await;
        });
    }
}
