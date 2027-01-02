//! Deleting and resetting Spaces.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, ErrorCode, SpaceId};
use tokio::sync::oneshot;

use crate::backend::{CreateProgress, CreateRequest, ProgressSink};

use super::remote::{is_remote, refuse_remote_control};
use super::state::{GateEntry, Hub, OpEnd, ensure_open, touch_op_version};
use super::types::{
    Operation, OperationHandle, operation_panicked, space_busy_error, space_not_found_error,
    space_not_running_error,
};

impl Hub {
    /// Deletes a Space's container and then its record, or cancels a create.
    pub async fn delete(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let creating = {
            let inner = self.lock();
            ensure_open(&inner)?;
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            match inner.ops.get(&id) {
                Some(op) if op.kind == Operation::Create => true,
                Some(_) => return Err(space_busy_error()),
                None => false,
            }
        };
        if creating {
            self.cancel_create(id).await?;
            return Ok(self.completed_handle(id));
        }
        let (handle, sender, serial) = {
            let mut inner = self.lock();
            ensure_open(&inner)?;
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            if inner.ops.contains_key(&id) {
                return Err(space_busy_error());
            }
            let op = self.new_op(&mut inner, Operation::Delete);
            let serial = op.serial;
            inner.ops.insert(id, op);
            touch_op_version(&mut inner, id);
            let (handle, sender) = self.op_channel(id);
            drop(inner);
            self.bump();
            (handle, sender, serial)
        };
        self.spawn_watched(id, serial, sender, move |hub| async move {
            OpEnd::Finish(hub.execute_delete(id).await)
        });
        Ok(handle)
    }

    /// Deletes a Space's container and recreates it with the same record.
    pub async fn reset(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let (handle, sender) = self.op_channel(id);
        let (verdict_sender, verdict_receiver) = oneshot::channel();
        let serial = {
            let mut inner = self.lock();
            ensure_open(&inner)?;
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            refuse_remote_control(&inner, id)?;
            if inner.ops.contains_key(&id) {
                return Err(space_busy_error());
            }
            let op = self.new_op(&mut inner, Operation::Reset);
            let serial = op.serial;
            inner.ops.insert(id, op);
            touch_op_version(&mut inner, id);
            drop(inner);
            self.bump();
            serial
        };
        self.spawn_watched(id, serial, sender, move |hub| async move {
            hub.execute_reset(id, serial, verdict_sender).await
        });
        match verdict_receiver.await {
            Ok(Ok(())) => Ok(handle),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(operation_panicked()),
        }
    }

    async fn execute_delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        self.close_port_best_effort(id).await;
        let remote = {
            let inner = self.lock();
            inner.state.spaces.get(&id).is_some_and(is_remote)
        };
        if !remote {
            match self.backend.delete(id).await {
                Ok(()) => {}
                Err(error) if error.code == ErrorCode::SpaceNotFound => {}
                Err(error) => return Err(error),
            }
        }
        self.remove_entry(id);
        let mut inner = self.lock();
        let previous = inner.state.clone();
        if inner.state.remove(id).is_err() {
            if remote {
                self.remotes.remove(id);
            }
            return Ok(());
        }
        self.commit(&mut inner, previous)?;
        if remote {
            self.remotes.remove(id);
        }
        inner.runtime.remove(&id);
        inner.failures.remove(&id);
        inner.cancel_errors.remove(&id);
        inner.projects.remove(&id);
        inner
            .orphans
            .retain(|orphan| SpaceId::from_container_name(&orphan.runtime.name) != Some(id));
        touch_op_version(&mut inner, id);
        drop(inner);
        self.bump();
        Ok(())
    }

    async fn execute_reset(
        self: Arc<Self>,
        id: SpaceId,
        serial: u64,
        verdict: oneshot::Sender<Result<(), CoreError>>,
    ) -> OpEnd {
        let limits = match self.ask_gate(id, serial, GateEntry::Omitted, verdict).await {
            Ok(limits) => limits,
            Err(end) => return end,
        };
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        self.close_port_best_effort(id).await;
        match self.backend.delete(id).await {
            Ok(()) => {}
            Err(error) if error.code == ErrorCode::SpaceNotFound => {}
            Err(error) => {
                self.release_start(id).await;
                return OpEnd::Finish(Err(error));
            }
        }
        self.project_clear_all(id);
        {
            let mut inner = self.lock();
            inner.ports.remove(&id);
            if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                inner.runtime.remove(&id);
                touch_op_version(&mut inner, id);
            }
        }
        let weak = Arc::downgrade(&self);
        let progress: ProgressSink = Arc::new(move |detail: CreateProgress| {
            if let Some(hub) = weak.upgrade() {
                {
                    let mut inner = hub.lock();
                    if let Some(op) = inner.ops.get_mut(&id)
                        && op.kind == Operation::Reset
                    {
                        op.detail = Some(detail);
                    }
                }
                hub.bump();
            }
        });
        let request = CreateRequest {
            id,
            memory_mb: limits.memory_mb,
        };
        let created = self.backend.create(request, progress).await;
        self.release_start(id).await;
        let created = match created {
            Ok(created) => created,
            Err(error) => return OpEnd::Finish(Err(error)),
        };
        {
            let mut inner = self.lock();
            if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                inner.runtime.insert(id, created);
                inner.ports_checked.insert(id);
                touch_op_version(&mut inner, id);
            }
        }
        OpEnd::Finish(Ok(()))
    }
}
