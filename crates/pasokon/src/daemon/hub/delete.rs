//! Deleting and resetting Spaces.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, ErrorCode, SpaceId};

use crate::backend::{CreateProgress, CreateRequest, ProgressSink};

use super::state::{Hub, OpState};
use super::types::{
    Operation, OperationHandle, space_busy_error, space_not_found_error, space_not_running_error,
};

impl Hub {
    /// Deletes a Space's container and then its record.
    pub async fn delete(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let (handle, sender) = {
            let mut inner = self.lock();
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            if inner.ops.contains_key(&id) {
                return Err(space_busy_error());
            }
            inner.ops.insert(
                id,
                OpState {
                    kind: Operation::Delete,
                    detail: None,
                },
            );
            let pair = self.op_channel(id);
            drop(inner);
            self.bump();
            pair
        };
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let result = hub.execute_delete(id).await;
            hub.finish_operation(id, result, sender).await;
        });
        Ok(handle)
    }

    /// Deletes a Space's container and recreates it with the same record.
    pub async fn reset(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let (handle, sender) =
            self.begin_operation_with_pause(id, Operation::Reset, Some(false))?;
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let result = hub.execute_reset(id).await;
            hub.finish_operation(id, result, sender).await;
        });
        Ok(handle)
    }

    async fn execute_delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        match self.backend.delete(id).await {
            Ok(()) => {}
            Err(error) if error.code == ErrorCode::SpaceNotFound => {}
            Err(error) => return Err(error),
        }
        let mut inner = self.lock();
        let previous = inner.state.clone();
        if inner.state.remove(id).is_err() {
            return Ok(());
        }
        self.commit(&mut inner, previous)?;
        inner.runtime.remove(&id);
        inner.failures.remove(&id);
        inner
            .orphans
            .retain(|orphan| SpaceId::from_container_name(&orphan.runtime.name) != Some(id));
        drop(inner);
        self.bump();
        Ok(())
    }

    async fn execute_reset(self: &Arc<Self>, id: SpaceId) -> Result<(), CoreError> {
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        match self.backend.delete(id).await {
            Ok(()) => {}
            Err(error) if error.code == ErrorCode::SpaceNotFound => {}
            Err(error) => return Err(error),
        }
        self.reserve_start(id).await?;
        let weak = Arc::downgrade(self);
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
            memory_mb: self.limits.memory_mb,
        };
        let created = self.backend.create(request, progress).await;
        self.release_start(id).await;
        let created = created?;
        {
            let mut inner = self.lock();
            inner.runtime.insert(id, created);
        }
        Ok(())
    }
}
