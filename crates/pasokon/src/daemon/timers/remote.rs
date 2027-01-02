//! Periodic capability checks for remote computers.

use std::sync::Arc;

use pasokon_core::SpaceId;

use crate::daemon::hub::{Hub, is_remote};

const EVERY_MS: u64 = 15_000;

impl Hub {
    pub(crate) fn schedule_remote_checks(self: &Arc<Self>, now: u64) {
        let ids = {
            let mut inner = self.lock();
            let due = match inner.last_remote_check_at {
                Some(at) => now >= at.saturating_add(EVERY_MS),
                None => true,
            };
            if !due || inner.remote_round_running {
                return;
            }
            inner.last_remote_check_at = Some(now);
            let ids: Vec<SpaceId> = inner
                .state
                .spaces
                .iter()
                .filter(|(id, record)| {
                    is_remote(record) && !inner.ops.contains_key(id) && self.remotes.has_token(**id)
                })
                .map(|(id, _)| *id)
                .collect();
            if ids.is_empty() {
                return;
            }
            inner.remote_round_running = true;
            ids
        };
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let mut tasks = Vec::new();
            for id in ids {
                let runner = Arc::clone(&hub);
                tasks.push(tokio::spawn(async move { runner.check_remote(id).await }));
            }
            for task in tasks {
                let _ = task.await;
            }
            hub.lock().remote_round_running = false;
        });
    }

    /// Reports whether a remote check round is still running, for tests.
    #[cfg(feature = "testing")]
    pub fn remote_round_running(&self) -> bool {
        self.lock().remote_round_running
    }
}
