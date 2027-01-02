//! One timer round and the one-second timer loop.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::SpaceId;
use tokio_util::sync::CancellationToken;

use crate::daemon::gate::cancel_calls_locked;
use crate::daemon::hub::{Hub, human_in_control_error};

impl Hub {
    /// Runs one timer round at the given time in milliseconds since 1970.
    pub async fn tick(self: &Arc<Self>, now: u64) {
        self.expire_requests(now);
        let marked = self.mark_idle_pauses(now);
        for (id, serial) in marked {
            let (handle, sender) = self.op_channel(id);
            drop(handle);
            self.spawn_pause_runner(id, serial, sender);
        }
        self.schedule_refresh(now);
        self.schedule_remote_checks(now);
        self.late_save(now);
    }

    fn expire_requests(&self, now: u64) {
        let mut changed = false;
        {
            let mut inner = self.lock();
            let ids: Vec<SpaceId> = inner.state.spaces.keys().copied().collect();
            for id in ids {
                let before_owner = match inner.state.spaces.get(&id) {
                    Some(record) => record.lease.owner(),
                    None => continue,
                };
                let expired = match inner.state.spaces.get_mut(&id) {
                    Some(record) => record.lease.expire(now),
                    None => None,
                };
                if expired.is_some() {
                    changed = true;
                    let after_owner = inner
                        .state
                        .spaces
                        .get(&id)
                        .map(|record| record.lease.owner());
                    if after_owner != Some(before_owner) {
                        cancel_calls_locked(&mut inner, id, &human_in_control_error());
                    }
                }
            }
            if changed {
                let _ = self.persist(&mut inner);
            }
        }
        if changed {
            self.bump();
        }
    }

    fn schedule_refresh(self: &Arc<Self>, now: u64) {
        let due = {
            let mut inner = self.lock();
            let due = match inner.last_refresh_at {
                Some(at) => now >= at.saturating_add(15_000),
                None => true,
            };
            if due && !inner.refresh_running {
                inner.refresh_running = true;
                inner.last_refresh_at = Some(now);
                true
            } else {
                false
            }
        };
        if due {
            let hub = Arc::clone(self);
            tokio::spawn(async move {
                let runner = Arc::clone(&hub);
                if tokio::spawn(async move { runner.refresh().await })
                    .await
                    .is_err()
                {
                    hub.lock().refresh_running = false;
                }
            });
        }
    }

    fn late_save(&self, now: u64) {
        let mut inner = self.lock();
        let due = inner.dirty && now >= inner.last_save_at.saturating_add(30_000);
        if due {
            let _ = self.persist(&mut inner);
        }
    }
}

/// Runs one timer round every second until shutdown, then saves state.
pub async fn run_timers(hub: Arc<Hub>, shutdown: CancellationToken) {
    let start = tokio::time::Instant::now() + Duration::from_secs(1);
    let mut interval = tokio::time::interval_at(start, Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = interval.tick() => {
                let now = hub.now();
                hub.tick(now).await;
            }
        }
    }
    let mut inner = hub.lock();
    let _ = hub.persist(&mut inner);
}
