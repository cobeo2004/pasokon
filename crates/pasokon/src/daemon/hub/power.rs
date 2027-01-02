//! Pausing, stopping and restarting Spaces.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon_core::{CoreError, ErrorCode, Limits, Power, SpaceId, should_pause};
use tokio::sync::oneshot;

use crate::remote::Trouble;

use super::remote::{is_remote, refuse_remote_control};
use super::state::{Hub, OpEnd, ensure_open, touch_op_version};
use super::types::{
    Operation, OperationHandle, space_busy_error, space_not_found_error, space_not_running_error,
};

type BeginResult =
    Result<(OperationHandle, oneshot::Sender<Result<(), CoreError>>, u64), CoreError>;

impl Hub {
    /// Returns the Space's operation version, used to notice a new connection.
    pub(crate) fn power_version(&self, id: SpaceId) -> u64 {
        self.lock().op_versions.get(&id).copied().unwrap_or(0)
    }

    /// Connects to a running Space, waiting at most ten seconds.
    pub(crate) async fn connect(&self, id: SpaceId) -> Result<SpacesdClient, CoreError> {
        let remote = {
            let inner = self.lock();
            inner.state.spaces.get(&id).is_some_and(is_remote)
        };
        if remote {
            return match tokio::time::timeout(Duration::from_secs(10), self.connect_remote(id))
                .await
            {
                Ok(result) => result,
                Err(_) => Err(Trouble::NotAnswering.error()),
            };
        }
        match tokio::time::timeout(Duration::from_secs(10), self.backend.connect(id)).await {
            Ok(result) => result,
            Err(_) => Err(CoreError::new(
                ErrorCode::BackendFailed,
                "The desktop did not answer in time.",
            )),
        }
    }

    pub async fn pause(
        self: &Arc<Self>,
        id: SpaceId,
        by_person: bool,
    ) -> Result<OperationHandle, CoreError> {
        let (handle, sender, serial) =
            self.begin_operation_with_pause(id, Operation::Pause, Some(by_person))?;
        self.spawn_watched(id, serial, sender, move |hub| async move {
            hub.execute_pause(id).await
        });
        Ok(handle)
    }

    /// Stops a running or paused Space and frees its memory.
    pub async fn stop(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        let (handle, sender, serial) =
            self.begin_operation_with_pause(id, Operation::Stop, None)?;
        self.spawn_watched(id, serial, sender, move |hub| async move {
            OpEnd::Finish(hub.execute_stop(id).await)
        });
        Ok(handle)
    }

    pub(super) fn begin_operation_with_pause(
        &self,
        id: SpaceId,
        kind: Operation,
        paused: Option<bool>,
    ) -> BeginResult {
        let mut inner = self.lock();
        ensure_open(&inner)?;
        if !inner.state.spaces.contains_key(&id) {
            return Err(space_not_found_error());
        }
        refuse_remote_control(&inner, id)?;
        if inner.ops.contains_key(&id) {
            return Err(space_busy_error());
        }
        let by_person = kind == Operation::Pause && paused == Some(true);
        let mut paused_before = None;
        if by_person {
            let current = inner
                .state
                .spaces
                .get(&id)
                .is_some_and(|record| record.paused_by_person);
            paused_before = Some(current);
            if !current {
                let previous = inner.state.clone();
                if let Some(record) = inner.state.spaces.get_mut(&id) {
                    record.paused_by_person = true;
                }
                self.commit(&mut inner, previous)?;
            }
        }
        let mut op = self.new_op(&mut inner, kind);
        op.by_person = by_person;
        op.paused_before = paused_before;
        let serial = op.serial;
        inner.ops.insert(id, op);
        touch_op_version(&mut inner, id);
        let (handle, sender) = self.op_channel(id);
        drop(inner);
        self.bump();
        Ok((handle, sender, serial))
    }

    pub(crate) fn spawn_pause_runner(
        self: &Arc<Self>,
        id: SpaceId,
        serial: u64,
        sender: oneshot::Sender<Result<(), CoreError>>,
    ) {
        self.spawn_watched(id, serial, sender, move |hub| async move {
            hub.execute_pause(id).await
        });
    }

    pub(crate) fn mark_idle_pauses(&self, now: u64) -> Vec<(SpaceId, u64)> {
        let mut inner = self.lock();
        if inner.closing {
            return Vec::new();
        }
        let limits: Limits = inner.limits;
        let ids: Vec<SpaceId> = inner.state.spaces.keys().copied().collect();
        let mut marked = Vec::new();
        for id in ids {
            if inner.state.spaces.get(&id).is_some_and(is_remote) {
                continue;
            }
            if inner.ops.contains_key(&id) {
                continue;
            }
            if inner.calls.values().any(|call| call.space_id == id) {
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
            let op = self.new_op(&mut inner, Operation::Pause);
            let serial = op.serial;
            inner.ops.insert(id, op);
            touch_op_version(&mut inner, id);
            marked.push((id, serial));
        }
        if !marked.is_empty() {
            drop(inner);
            self.bump();
        }
        marked
    }

    async fn execute_pause(&self, id: SpaceId) -> OpEnd {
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
                OpEnd::Finish(Ok(()))
            }
            Err(_) if !by_person => {
                let now = self.now();
                let mut inner = self.lock();
                if let Some(record) = inner.state.spaces.get_mut(&id) {
                    record.last_active_at = now;
                    inner.dirty = true;
                }
                drop(inner);
                OpEnd::FinishKeepFailure(Ok(()))
            }
            Err(error) => {
                // It may have paused the desktop before failing, so look again.
                self.refresh().await;
                let mut inner = self.lock();
                if inner.backend_error.is_some() {
                    if let Some(op) = inner.ops.get_mut(&id) {
                        op.paused_before = None;
                    }
                    drop(inner);
                    return OpEnd::Finish(Err(error));
                }
                let paused = inner
                    .runtime
                    .get(&id)
                    .is_some_and(|runtime| runtime.runtime.power == Power::Paused);
                drop(inner);
                OpEnd::Finish(if paused { Ok(()) } else { Err(error) })
            }
        }
    }

    async fn execute_stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.cancel_and_wait(id, space_not_running_error(), Duration::from_millis(500))
            .await;
        self.close_port_best_effort(id).await;
        self.backend.stop(id).await?;
        {
            let mut inner = self.lock();
            inner.drop_stopped_port(id);
            if let Some(runtime) = inner.runtime.get_mut(&id) {
                runtime.runtime.power = Power::Stopped;
            }
            touch_op_version(&mut inner, id);
        }
        self.project_clear_server(id);
        Ok(())
    }
}
