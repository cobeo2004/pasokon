//! Reading the change number and closing the hub for shutdown.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::SpaceId;

use super::state::Hub;
use super::types::{Operation, daemon_not_running_error};

const SHUTDOWN_PORTS_LIMIT: Duration = Duration::from_secs(3);

impl Hub {
    /// Returns the current change number.
    pub fn version(&self) -> u64 {
        *self.changes.borrow()
    }

    /// Refuses new work, cancels running calls and creates, waits for operations
    /// until the limit and saves.
    pub async fn close(self: &Arc<Self>, limit: Duration) {
        let creates: Vec<SpaceId> = {
            let mut inner = self.lock();
            inner.closing = true;
            let closing = daemon_not_running_error();
            for call in inner.calls.values_mut() {
                call.error = Some(closing.clone());
                call.cancelled.cancel();
            }
            inner
                .ops
                .iter()
                .filter(|(_, op)| op.kind == Operation::Create)
                .map(|(id, _)| *id)
                .collect()
        };
        self.bump();
        for id in creates {
            let hub = Arc::clone(self);
            tokio::spawn(async move {
                let _ = hub.cancel_create(id).await;
            });
        }
        self.close_ports_for_shutdown().await;
        let deadline = tokio::time::Instant::now() + limit;
        let mut receiver = self.changes.subscribe();
        loop {
            let ops_left = {
                let inner = self.lock();
                !inner.ops.is_empty()
                    || !inner.calls.is_empty()
                    || !inner.orphan_ops.is_empty()
                    || inner.projects.values().any(|live| live.committing)
            };
            if !ops_left {
                break;
            }
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            match tokio::time::timeout_at(deadline, receiver.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => tokio::time::sleep(Duration::from_millis(10)).await,
                Err(_) => {}
            }
        }
        let mut inner = self.lock();
        let _ = self.persist(&mut inner);
    }

    async fn close_ports_for_shutdown(&self) {
        let ids: Vec<SpaceId> = {
            let mut inner = self.lock();
            for entry in inner.ports.values_mut() {
                entry.closing = true;
            }
            inner.ports.keys().copied().collect()
        };
        if ids.is_empty() {
            return;
        }
        let closes = ids.into_iter().map(|id| async move {
            // An open that is under way ends first, or its port would outlive this close.
            let turn = self.port_turn(id);
            let _held = turn.lock().await;
            if !self.lock().ports.contains_key(&id) {
                return;
            }
            if self.backend_closed(id).await {
                if self.remove_entry(id) {
                    crate::daemon::log::port_closed(id);
                }
            } else {
                crate::daemon::log::port_close_failed(id);
            }
        });
        let _ = tokio::time::timeout(SHUTDOWN_PORTS_LIMIT, futures_util::future::join_all(closes))
            .await;
    }
}
