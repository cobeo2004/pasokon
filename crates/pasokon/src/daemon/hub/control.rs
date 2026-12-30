//! Taking control for a person and handing it back to agents.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, Power, Private, Request, SpaceId};
use tokio_util::sync::CancellationToken;

use super::state::Hub;
use super::types::{
    Operation, TakeOutcome, human_in_control_error, space_not_found_error, space_not_running_error,
};

impl Hub {
    /// Gives a person control, cancels running calls and starts a paused Space.
    pub async fn take(self: &Arc<Self>, id: SpaceId) -> Result<TakeOutcome, CoreError> {
        let now = self.now();
        let (epoch, saved, noted, needs_start, wait_pause) = {
            let mut inner = self.lock();
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_running_error());
            }
            let op_kind = inner.ops.get(&id).map(|op| op.kind);
            let mut wait_pause = false;
            let mut needs_start = false;
            match op_kind {
                Some(Operation::Pause) => wait_pause = true,
                Some(Operation::Start) | Some(Operation::Restart) => {}
                Some(_) => return Err(space_not_running_error()),
                None => {
                    if inner.failures.contains_key(&id) {
                        return Err(space_not_running_error());
                    }
                    match inner.runtime.get(&id).map(|runtime| runtime.runtime.power) {
                        Some(Power::Running) => {}
                        Some(Power::Paused) => needs_start = true,
                        Some(Power::Stopped) | None => return Err(space_not_running_error()),
                    }
                }
            }
            let noted: Vec<(u64, CancellationToken)> = inner
                .calls
                .iter()
                .filter(|(_, call)| call.space_id == id)
                .map(|(call_id, call)| (*call_id, call.cancelled.clone()))
                .collect();
            let (epoch, changed) = match inner.state.spaces.get_mut(&id) {
                Some(record) => {
                    let changed = record.lease.take(now);
                    record.last_active_at = now;
                    (record.lease.epoch(), changed)
                }
                None => return Err(space_not_running_error()),
            };
            if changed {
                inner.dirty = true;
            }
            let saved = self.persist(&mut inner);
            let epoch = match inner.state.spaces.get(&id) {
                Some(record) => record.lease.epoch(),
                None => epoch,
            };
            drop(inner);
            self.bump();
            (epoch, saved, noted, needs_start, wait_pause)
        };
        self.cancel_noted(noted, human_in_control_error(), Duration::from_millis(500))
            .await;
        if wait_pause {
            self.wait_op_clear(id).await;
            let paused = {
                let inner = self.lock();
                inner
                    .runtime
                    .get(&id)
                    .is_some_and(|runtime| runtime.runtime.power == Power::Paused)
            };
            if paused {
                self.start_and_wait(id).await;
            }
        } else if needs_start {
            self.start_and_wait(id).await;
        }
        Ok(TakeOutcome { epoch, saved })
    }

    /// Hands control back to agents when the epoch matches, storing an optional note.
    pub fn hand_back(
        &self,
        id: SpaceId,
        epoch: u64,
        note: Option<Private>,
    ) -> Result<Option<Request>, CoreError> {
        let now = self.now();
        let mut inner = self.lock();
        if !inner.state.spaces.contains_key(&id) {
            return Err(space_not_found_error());
        }
        let previous = inner.state.clone();
        let returned = match inner.state.spaces.get_mut(&id) {
            Some(record) => {
                let returned = record.lease.hand_back(epoch, note, now)?;
                record.last_active_at = now;
                returned
            }
            None => return Err(space_not_found_error()),
        };
        self.commit(&mut inner, previous)?;
        drop(inner);
        self.bump();
        Ok(returned)
    }

    async fn start_and_wait(self: &Arc<Self>, id: SpaceId) {
        if let Ok(handle) = self.start(id).await {
            let _ = handle.wait().await;
        }
    }

    async fn wait_op_clear(&self, id: SpaceId) {
        let mut receiver = self.changes.subscribe();
        loop {
            let _ = *receiver.borrow_and_update();
            let busy = {
                let inner = self.lock();
                inner.ops.contains_key(&id)
            };
            if !busy {
                break;
            }
            if receiver.changed().await.is_err() {
                break;
            }
        }
    }
}
