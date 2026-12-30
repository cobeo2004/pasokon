//! Call contexts, running call guards and cancellation helpers.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CallKind, CoreError, ErrorCode, SpaceId};
use tokio_util::sync::CancellationToken;

use crate::daemon::hub::Hub;
use crate::daemon::hub::Inner;
use crate::daemon::hub::RunningCall;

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
    agent_id: String,
    epoch: u64,
    kind: CallKind,
}

impl CallGuard {
    pub(crate) fn new(
        hub: Arc<Hub>,
        space_id: SpaceId,
        call_id: u64,
        agent_id: String,
        epoch: u64,
        kind: CallKind,
    ) -> Self {
        Self {
            hub,
            space_id,
            call_id,
            agent_id,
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
                record.lease.end_change(&self.agent_id, self.epoch, now);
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

pub(crate) fn running_call(space_id: SpaceId, cancelled: CancellationToken) -> RunningCall {
    RunningCall {
        space_id,
        error: None,
        cancelled,
    }
}
