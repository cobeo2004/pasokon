//! Pausing, stopping and restarting Spaces.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, Limits, Power, SpaceId, should_pause};
use tokio::sync::oneshot;

use super::state::{Hub, OpEnd, OpState, touch_op_version};
use super::types::{
    Operation, OperationHandle, space_busy_error, space_not_found_error, space_not_running_error,
};

impl Hub {
    pub async fn pause(
        self: &Arc<Self>,
        id: SpaceId,
        by_person: bool,
    ) -> Result<OperationHandle, CoreError> {
        let (handle, sender) =
            self.begin_operation_with_pause(id, Operation::Pause, Some(by_person))?;
        self.spawn_watched(id, sender, move |hub| async move {
            OpEnd::Finish(hub.execute_pause(id).await)
        });
        Ok(handle)
    }

    /// Stops a running or paused Space and frees its memory.
    pub async fn stop(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let (handle, sender) = self.begin_operation_with_pause(id, Operation::Stop, Some(false))?;
        self.spawn_watched(id, sender, move |hub| async move {
            OpEnd::Finish(hub.execute_stop(id).await)
        });
        Ok(handle)
    }

    /// Stops and then starts a Space as one operation.
    pub async fn restart(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let (handle, sender) =
            self.begin_operation_with_pause(id, Operation::Restart, Some(false))?;
        self.spawn_watched(id, sender, move |hub| async move {
            OpEnd::Finish(hub.execute_restart(id).await)
        });
        Ok(handle)
    }

    pub(super) fn begin_operation_with_pause(
        &self,
        id: SpaceId,
        kind: Operation,
        paused: Option<bool>,
    ) -> Result<(OperationHandle, oneshot::Sender<Result<(), CoreError>>), CoreError> {
        let mut inner = self.lock();
        if !inner.state.spaces.contains_key(&id) {
            return Err(space_not_found_error());
        }
        if inner.ops.contains_key(&id) {
            return Err(space_busy_error());
        }
        if let Some(value) = paused {
            let current = match inner.state.spaces.get(&id) {
                Some(record) => record.paused_by_person,
                None => false,
            };
            if current != value {
                let previous = inner.state.clone();
                if let Some(record) = inner.state.spaces.get_mut(&id) {
                    record.paused_by_person = value;
                }
                self.commit(&mut inner, previous)?;
            }
        }
        let by_person = kind == Operation::Pause && paused == Some(true);
        inner.ops.insert(
            id,
            OpState {
                kind,
                detail: None,
                by_person,
            },
        );
        touch_op_version(&mut inner, id);
        let (handle, sender) = self.op_channel(id);
        drop(inner);
        self.bump();
        Ok((handle, sender))
    }

    pub(crate) fn spawn_pause_runner(
        self: &Arc<Self>,
        id: SpaceId,
        sender: oneshot::Sender<Result<(), CoreError>>,
    ) {
        self.spawn_watched(id, sender, move |hub| async move {
            OpEnd::Finish(hub.execute_pause(id).await)
        });
    }

    pub(crate) fn mark_idle_pauses(&self, now: u64) -> Vec<SpaceId> {
        let mut inner = self.lock();
        let limits: Limits = inner.limits;
        let ids: Vec<SpaceId> = inner.state.spaces.keys().copied().collect();
        let mut marked = Vec::new();
        for id in ids {
            if inner.ops.contains_key(&id) {
                continue;
            }
            if inner.calls.values().any(|call| call.space_id == id) {
                continue;
            }
            if inner.failures.contains_key(&id) {
                continue;
            }
            let running = inner
                .runtime
                .get(&id)
                .is_some_and(|runtime| runtime.runtime.power == Power::Running);
            if !running {
                continue;
            }
            let eligible = match inner.state.spaces.get(&id) {
                Some(record) => should_pause(
                    Power::Running,
                    record.lease.owner(),
                    record.lease.running_changes(),
                    record.last_active_at,
                    now,
                    &limits,
                ),
                None => false,
            };
            if !eligible {
                continue;
            }
            let paused_by_person = inner
                .state
                .spaces
                .get(&id)
                .is_some_and(|record| record.paused_by_person);
            if paused_by_person {
                let previous = inner.state.clone();
                if let Some(record) = inner.state.spaces.get_mut(&id) {
                    record.paused_by_person = false;
                }
                if !self.persist(&mut inner) {
                    inner.state = previous;
                    continue;
                }
            }
            inner.ops.insert(
                id,
                OpState {
                    kind: Operation::Pause,
                    detail: None,
                    by_person: false,
                },
            );
            touch_op_version(&mut inner, id);
            marked.push(id);
        }
        if !marked.is_empty() {
            drop(inner);
            self.bump();
        }
        marked
    }

    async fn execute_pause(&self, id: SpaceId) -> Result<(), CoreError> {
        let by_person = {
            let inner = self.lock();
            inner.ops.get(&id).is_some_and(|op| op.by_person)
        };
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        match self.backend.pause(id).await {
            Ok(()) => {
                let mut inner = self.lock();
                if let Some(runtime) = inner.runtime.get_mut(&id) {
                    runtime.runtime.power = Power::Paused;
                }
                touch_op_version(&mut inner, id);
                drop(inner);
                Ok(())
            }
            Err(_) if !by_person => {
                let now = self.now();
                let mut inner = self.lock();
                if let Some(record) = inner.state.spaces.get_mut(&id) {
                    record.last_active_at = now;
                    inner.dirty = true;
                }
                drop(inner);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    async fn execute_stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        self.backend.stop(id).await?;
        let mut inner = self.lock();
        if let Some(runtime) = inner.runtime.get_mut(&id) {
            runtime.runtime.power = Power::Stopped;
        }
        touch_op_version(&mut inner, id);
        drop(inner);
        Ok(())
    }

    async fn execute_restart(&self, id: SpaceId) -> Result<(), CoreError> {
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        self.backend.stop(id).await?;
        self.reserve_start(id).await?;
        let started = self.backend.start(id).await;
        self.release_start(id).await;
        started?;
        let mut inner = self.lock();
        if let Some(runtime) = inner.runtime.get_mut(&id) {
            runtime.runtime.power = Power::Running;
        }
        touch_op_version(&mut inner, id);
        drop(inner);
        Ok(())
    }
}
