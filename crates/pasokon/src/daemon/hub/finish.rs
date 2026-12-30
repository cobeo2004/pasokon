//! Finishing operations, applying success effects and handling panics.

use std::future::Future;
use std::sync::Arc;

use pasokon_core::{CoreError, Limits, SpaceId};
use tokio::sync::oneshot;

use super::state::{GateEntry, Hub, Inner, OpEnd, OpState, touch_op_version};
use super::types::{Operation, operation_panicked};

impl Hub {
    pub(crate) async fn ask_gate(
        &self,
        id: SpaceId,
        serial: u64,
        entry: GateEntry,
        verdict: oneshot::Sender<Result<(), CoreError>>,
    ) -> Result<Limits, OpEnd> {
        match self.reserve_start(id, entry).await {
            Ok(limits) => {
                self.mark_gate_accepted(id, serial);
                let _ = verdict.send(Ok(()));
                Ok(limits)
            }
            Err(error) => {
                self.refuse_operation(id, serial).await;
                let _ = verdict.send(Err(error.clone()));
                Err(OpEnd::Quiet(Err(error)))
            }
        }
    }

    pub(crate) fn spawn_watched<F, Fut>(
        self: &Arc<Self>,
        id: SpaceId,
        serial: u64,
        sender: oneshot::Sender<Result<(), CoreError>>,
        body: F,
    ) where
        F: FnOnce(Arc<Hub>) -> Fut + Send + 'static,
        Fut: Future<Output = OpEnd> + Send + 'static,
    {
        let hub = Arc::clone(self);
        let runner = Arc::clone(self);
        let joined = tokio::spawn(body(runner));
        tokio::spawn(async move {
            match joined.await {
                Ok(OpEnd::Finish(result)) => {
                    hub.finish_operation(id, serial, result, sender, true).await
                }
                Ok(OpEnd::FinishKeepFailure(result)) => {
                    hub.finish_operation(id, serial, result, sender, false)
                        .await
                }
                Ok(OpEnd::Quiet(result)) => {
                    let _ = sender.send(result);
                }
                Err(_) => hub.finish_panicked_operation(id, serial, sender).await,
            }
        });
    }

    pub(crate) async fn finish_operation(
        &self,
        id: SpaceId,
        serial: u64,
        result: Result<(), CoreError>,
        sender: oneshot::Sender<Result<(), CoreError>>,
        clear_failure: bool,
    ) {
        let now = self.now();
        let mut matched = false;
        {
            let mut inner = self.lock();
            if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                matched = true;
                let ended = inner.ops.remove(&id);
                let ended_kind = ended.as_ref().map(|op| op.kind);
                inner.cancelled_creates.remove(&id);
                match &result {
                    Ok(()) => {
                        if clear_failure {
                            inner.failures.remove(&id);
                        }
                        let mut unpaused = false;
                        if let Some(record) = inner.state.spaces.get_mut(&id) {
                            record.last_active_at = now;
                            unpaused =
                                record.paused_by_person && ended_kind != Some(Operation::Pause);
                            if unpaused {
                                record.paused_by_person = false;
                            }
                            inner.dirty = true;
                        }
                        if unpaused {
                            let _ = self.persist(&mut inner);
                        }
                    }
                    Err(error) => {
                        let restored = ended
                            .as_ref()
                            .is_some_and(|op| restore_paused_by_person(&mut inner, id, op));
                        if restored {
                            let _ = self.persist(&mut inner);
                        }
                        inner.failures.insert(id, error.message.clone());
                    }
                }
                touch_op_version(&mut inner, id);
            }
        }
        if matched {
            self.bump();
            self.refresh().await;
            if let Err(error) = &result {
                crate::daemon::log::operation_failed(error.code);
            }
        }
        let _ = sender.send(result);
    }

    async fn finish_panicked_operation(
        &self,
        id: SpaceId,
        serial: u64,
        sender: oneshot::Sender<Result<(), CoreError>>,
    ) {
        let owns = {
            let inner = self.lock();
            inner.ops.get(&id).is_some_and(|op| op.serial == serial)
        };
        if !owns {
            let _ = sender.send(Err(operation_panicked()));
            return;
        }
        self.release_start(id).await;
        let error = operation_panicked();
        let mut removed = false;
        {
            let mut inner = self.lock();
            if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                removed = true;
                let ended = inner.ops.remove(&id);
                if let Some(op) = &ended {
                    restore_paused_by_person(&mut inner, id, op);
                }
                inner.cancelled_creates.remove(&id);
                inner.failures.insert(id, error.message.clone());
                touch_op_version(&mut inner, id);
                let _ = self.persist(&mut inner);
            }
        }
        if removed {
            self.bump();
            self.refresh().await;
        }
        let _ = sender.send(Err(error));
    }

    pub(crate) fn new_op(&self, inner: &mut Inner, kind: Operation) -> OpState {
        let serial = next_serial(inner);
        OpState {
            kind,
            detail: None,
            by_person: false,
            paused_before: None,
            serial,
            gate_accepted: false,
        }
    }
}

fn restore_paused_by_person(inner: &mut Inner, id: SpaceId, op: &OpState) -> bool {
    if op.kind != Operation::Pause {
        return false;
    }
    let Some(before) = op.paused_before else {
        return false;
    };
    let Some(record) = inner.state.spaces.get_mut(&id) else {
        return false;
    };
    if record.paused_by_person == before {
        return false;
    }
    record.paused_by_person = before;
    inner.dirty = true;
    true
}

pub(crate) fn next_serial(inner: &mut Inner) -> u64 {
    let serial = inner.next_op_serial.wrapping_add(1);
    inner.next_op_serial = serial;
    serial
}
