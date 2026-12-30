//! Taking control for a person and handing it back to agents.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, Power, Private, Request, SpaceId};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::daemon::gate::cancel_calls_locked;

use super::state::{Hub, ensure_open};
use super::types::{
    Operation, TakeOutcome, human_in_control_error, operation_panicked, space_not_found_error,
    space_not_running_error,
};

impl Hub {
    /// Gives a person control, cancels running calls and starts a paused Space.
    pub async fn take(self: &Arc<Self>, id: SpaceId) -> Result<TakeOutcome, CoreError> {
        let now = self.now();
        let (epoch, saved, noted, needs_start, wait_pause, wait_gate) = {
            let mut inner = self.lock();
            ensure_open(&inner)?;
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_running_error());
            }
            let op_info = inner.ops.get(&id).map(|op| (op.kind, op.gate_accepted));
            let mut wait_pause = false;
            let mut needs_start = false;
            let mut wait_gate = false;
            match op_info {
                Some((Operation::Pause, _)) => wait_pause = true,
                Some((Operation::Start, accepted)) | Some((Operation::Restart, accepted)) => {
                    wait_gate = !accepted;
                }
                Some(_) => return Err(space_not_running_error()),
                None => match inner.runtime.get(&id).map(|runtime| runtime.runtime.power) {
                    Some(Power::Running) => {}
                    Some(Power::Paused) => needs_start = true,
                    Some(Power::Stopped) | None => return Err(space_not_running_error()),
                },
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
            cancel_calls_locked(&mut inner, id, &human_in_control_error());
            let saved = self.persist(&mut inner);
            let epoch = match inner.state.spaces.get(&id) {
                Some(record) => record.lease.epoch(),
                None => epoch,
            };
            drop(inner);
            self.bump();
            (epoch, saved, noted, needs_start, wait_pause, wait_gate)
        };
        let (sender, receiver) = oneshot::channel();
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            hub.wait_noted(&noted, Duration::from_millis(500)).await;
            let mut should_start = needs_start;
            if wait_gate {
                let mut receiver = hub.changes.subscribe();
                loop {
                    let _ = *receiver.borrow_and_update();
                    let pending = {
                        let inner = hub.lock();
                        inner.ops.get(&id).is_some_and(|op| !op.gate_accepted)
                    };
                    if !pending {
                        break;
                    }
                    if receiver.changed().await.is_err() {
                        break;
                    }
                }
                let (accepted, paused) = {
                    let inner = hub.lock();
                    (
                        inner.ops.get(&id).is_some_and(|op| op.gate_accepted),
                        inner
                            .runtime
                            .get(&id)
                            .is_some_and(|runtime| runtime.runtime.power == Power::Paused),
                    )
                };
                should_start = !accepted && paused;
            }
            if wait_pause {
                hub.wait_op_clear(id).await;
                let paused = {
                    let inner = hub.lock();
                    inner
                        .runtime
                        .get(&id)
                        .is_some_and(|runtime| runtime.runtime.power == Power::Paused)
                };
                should_start = paused;
            }
            let mut start_error = None;
            if should_start && let Err(error) = hub.start(id).await {
                start_error = Some(error);
            }
            let _ = sender.send(start_error);
        });
        let start_error = match receiver.await {
            Ok(error) => error,
            Err(_) => Some(operation_panicked()),
        };
        Ok(TakeOutcome {
            epoch,
            saved,
            start_error,
        })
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
