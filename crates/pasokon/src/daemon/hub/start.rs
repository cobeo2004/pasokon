//! Starting Spaces.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, Power, SpaceId};
use tokio::sync::oneshot;

use super::state::{GateEntry, Hub, OpEnd, touch_op_version};
use super::types::{
    Operation, OperationHandle, operation_panicked, space_busy_error, space_not_found_error,
    space_not_running_error,
};

impl Hub {
    pub async fn start(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let serial = {
            let mut inner = self.lock();
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            if inner.ops.contains_key(&id) {
                return Err(space_busy_error());
            }
            let power = inner.runtime.get(&id).map(|runtime| runtime.runtime.power);
            if power == Some(Power::Running) {
                let now = self.now();
                if let Some(record) = inner.state.spaces.get_mut(&id) {
                    record.last_active_at = now;
                    inner.dirty = true;
                }
                drop(inner);
                self.bump();
                return Ok(self.completed_handle(id));
            }
            let op = self.new_op(&mut inner, Operation::Start);
            let serial = op.serial;
            inner.ops.insert(id, op);
            touch_op_version(&mut inner, id);
            drop(inner);
            self.bump();
            serial
        };
        let (handle, sender) = self.op_channel(id);
        let (verdict_sender, verdict_receiver) = oneshot::channel();
        self.spawn_watched(id, serial, sender, move |hub| async move {
            hub.start_body(id, serial, verdict_sender).await
        });
        match verdict_receiver.await {
            Ok(Ok(())) => Ok(handle),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(operation_panicked()),
        }
    }

    /// Stops and then starts a Space as one operation after the gate accepts.
    pub async fn restart(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let (handle, sender) = self.op_channel(id);
        let (verdict_sender, verdict_receiver) = oneshot::channel();
        let serial = {
            let mut inner = self.lock();
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            if inner.ops.contains_key(&id) {
                return Err(space_busy_error());
            }
            let op = self.new_op(&mut inner, Operation::Restart);
            let serial = op.serial;
            inner.ops.insert(id, op);
            touch_op_version(&mut inner, id);
            drop(inner);
            self.bump();
            serial
        };
        self.spawn_watched(id, serial, sender, move |hub| async move {
            hub.execute_restart(id, serial, verdict_sender).await
        });
        match verdict_receiver.await {
            Ok(Ok(())) => Ok(handle),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(operation_panicked()),
        }
    }

    async fn start_body(
        self: Arc<Self>,
        id: SpaceId,
        serial: u64,
        verdict: oneshot::Sender<Result<(), CoreError>>,
    ) -> OpEnd {
        if let Err(error) = self.reserve_start(id, GateEntry::AsIs).await {
            self.refuse_operation(id, serial).await;
            let _ = verdict.send(Err(error.clone()));
            return OpEnd::Quiet(Err(error));
        }
        self.mark_gate_accepted(id, serial);
        let _ = verdict.send(Ok(()));
        let started = self.backend.start(id).await;
        self.release_start(id).await;
        match started {
            Ok(()) => {
                let mut inner = self.lock();
                if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                    if let Some(runtime) = inner.runtime.get_mut(&id) {
                        runtime.runtime.power = Power::Running;
                    }
                    touch_op_version(&mut inner, id);
                }
                drop(inner);
                OpEnd::Finish(Ok(()))
            }
            Err(error) => OpEnd::Finish(Err(error)),
        }
    }

    async fn execute_restart(
        self: Arc<Self>,
        id: SpaceId,
        serial: u64,
        verdict: oneshot::Sender<Result<(), CoreError>>,
    ) -> OpEnd {
        if let Err(error) = self.reserve_start(id, GateEntry::Stopped).await {
            self.refuse_operation(id, serial).await;
            let _ = verdict.send(Err(error.clone()));
            return OpEnd::Quiet(Err(error));
        }
        self.mark_gate_accepted(id, serial);
        let _ = verdict.send(Ok(()));
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        match self.backend.stop(id).await {
            Ok(()) => {}
            Err(error) => {
                self.release_start(id).await;
                return OpEnd::Finish(Err(error));
            }
        }
        {
            let mut inner = self.lock();
            if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                if let Some(runtime) = inner.runtime.get_mut(&id) {
                    runtime.runtime.power = Power::Stopped;
                }
                touch_op_version(&mut inner, id);
            }
        }
        let started = self.backend.start(id).await;
        self.release_start(id).await;
        if let Err(error) = started {
            return OpEnd::Finish(Err(error));
        }
        {
            let mut inner = self.lock();
            if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                if let Some(runtime) = inner.runtime.get_mut(&id) {
                    runtime.runtime.power = Power::Running;
                }
                touch_op_version(&mut inner, id);
            }
        }
        OpEnd::Finish(Ok(()))
    }
}
