//! Call contexts, running call guards and cancellation helpers.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{Actor, CallKind, CoreError, ErrorCode, Owner, SpaceId};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::daemon::hub::Inner;
use crate::daemon::hub::RunningCall;
use crate::daemon::hub::{Hub, OperationHandle};

/// The lease epoch and cancellation token given to an agent call's work future.
pub struct CallContext {
    /// The lease epoch when the call was admitted.
    pub epoch: u64,
    /// Cancelled when a person takes control, the lease changes, or the Space changes power.
    pub cancelled: CancellationToken,
}

pub(crate) struct CallGuard {
    hub: Arc<Hub>,
    space_id: SpaceId,
    call_id: u64,
    actor: Actor,
    epoch: u64,
    kind: CallKind,
}

impl CallGuard {
    pub(crate) fn new(
        hub: Arc<Hub>,
        space_id: SpaceId,
        call_id: u64,
        actor: Actor,
        epoch: u64,
        kind: CallKind,
    ) -> Self {
        Self {
            hub,
            space_id,
            call_id,
            actor,
            epoch,
            kind,
        }
    }
}

impl Drop for CallGuard {
    fn drop(&mut self) {
        let now = self.hub.now();
        let mut inner = self.hub.lock();
        inner.calls.remove(&self.call_id);
        if let Some(record) = inner.state.spaces.get_mut(&self.space_id) {
            if self.kind == CallKind::Change {
                match &self.actor {
                    Actor::Agent(agent) => {
                        record.lease.end_change(&agent.id, self.epoch, now);
                    }
                    Actor::Person => record.lease.end_person_run(self.epoch),
                }
            }
            record.last_active_at = now;
            inner.dirty = true;
        }
        drop(inner);
        self.hub.bump();
    }
}

impl Hub {
    pub(crate) async fn cancel_and_wait(
        &self,
        space_id: SpaceId,
        error: CoreError,
        wait: Duration,
    ) {
        let noted = {
            let inner = self.lock();
            inner
                .calls
                .iter()
                .filter(|(_, call)| call.space_id == space_id)
                .map(|(call_id, call)| (*call_id, call.cancelled.clone()))
                .collect()
        };
        self.cancel_noted(noted, error, wait).await;
    }

    pub(crate) async fn cancel_noted(
        &self,
        noted: Vec<(u64, CancellationToken)>,
        error: CoreError,
        wait: Duration,
    ) {
        if noted.is_empty() {
            return;
        }
        {
            let mut inner = self.lock();
            for (call_id, _) in &noted {
                if let Some(call) = inner.calls.get_mut(call_id) {
                    call.error = Some(error.clone());
                }
            }
        }
        for (_, token) in &noted {
            token.cancel();
        }
        self.wait_noted(&noted, wait).await;
    }

    pub(crate) async fn wait_noted(&self, noted: &[(u64, CancellationToken)], wait: Duration) {
        if noted.is_empty() || wait.is_zero() {
            return;
        }
        let deadline = tokio::time::Instant::now() + wait;
        let mut receiver = self.changes.subscribe();
        loop {
            let done = {
                let inner = self.lock();
                noted
                    .iter()
                    .all(|(call_id, _)| !inner.calls.contains_key(call_id))
            };
            if done || tokio::time::Instant::now() >= deadline {
                break;
            }
            let _ = tokio::time::timeout_at(deadline, receiver.changed()).await;
        }
    }
}

pub(crate) fn cancel_calls_locked(inner: &mut Inner, space_id: SpaceId, error: &CoreError) {
    for call in inner.calls.values_mut() {
        if call.space_id == space_id {
            call.error = Some(error.clone());
            call.cancelled.cancel();
        }
    }
}

pub(crate) fn cancel_fallback() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotRunning, "The call was cancelled.")
}

pub(crate) fn cancel_reason(hub: &Hub, call_id: u64) -> CoreError {
    let inner = hub.lock();
    match inner
        .calls
        .get(&call_id)
        .and_then(|call| call.error.clone())
    {
        Some(error) => error,
        None => cancel_fallback(),
    }
}

pub(crate) fn owner_is_agent(hub: &Hub, id: SpaceId) -> bool {
    let inner = hub.lock();
    inner
        .state
        .spaces
        .get(&id)
        .is_some_and(|record| record.lease.owner() == Owner::Agent)
}

pub(crate) async fn wait_human_takeover(
    hub: &Hub,
    id: SpaceId,
    receiver: &mut watch::Receiver<u64>,
) {
    while owner_is_agent(hub, id) {
        if receiver.changed().await.is_err() {
            return;
        }
    }
}

pub(crate) fn running_call(space_id: SpaceId, cancelled: CancellationToken) -> RunningCall {
    RunningCall {
        space_id,
        error: None,
        cancelled,
    }
}

pub(crate) enum StartWait {
    Continued,
    OwnerChanged,
    TimedOut,
    Failed(CoreError),
}

pub(crate) async fn wait_for_start(
    hub: &Hub,
    id: SpaceId,
    handle: OperationHandle,
    receiver: &mut tokio::sync::watch::Receiver<u64>,
    deadline: tokio::time::Instant,
) -> Result<StartWait, CoreError> {
    let wait = handle.wait();
    tokio::pin!(wait);
    loop {
        let _ = *receiver.borrow_and_update();
        let owner = {
            let inner = hub.lock();
            inner
                .state
                .spaces
                .get(&id)
                .map(|record| record.lease.owner())
        };
        if owner != Some(Owner::Agent) {
            return Ok(StartWait::OwnerChanged);
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(StartWait::TimedOut);
        }
        tokio::select! {
            result = &mut wait => {
                return Ok(match result {
                    Ok(()) => StartWait::Continued,
                    Err(error) => StartWait::Failed(error),
                });
            }
            changed = receiver.changed() => {
                if changed.is_err() {
                    return Err(CoreError::new(
                        ErrorCode::BackendFailed,
                        "The hub stopped.",
                    ));
                }
            }
            _ = tokio::time::sleep_until(deadline) => {}
        }
    }
}
