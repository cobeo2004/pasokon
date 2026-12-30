//! Running agent calls against the lease and cancellation.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{AgentRef, CallKind, CoreError, ErrorCode, Owner, Power, SpaceId};
use tokio_util::sync::CancellationToken;

use crate::daemon::hub::{
    Hub, Operation, human_in_control_error, person_paused_error, space_busy_error,
    space_not_found_error, space_not_running_error,
};

use super::running::{CallContext, CallGuard, cancel_fallback, running_call};

enum Action {
    Proceed {
        epoch: u64,
        call_id: u64,
        cancelled: CancellationToken,
    },
    StartIdle,
    Wait(tokio::time::Instant),
}

impl Hub {
    /// Admits an agent call under the lease, then runs its work raced against cancellation.
    pub async fn run_call<T, F, Fut>(
        self: &Arc<Self>,
        id: SpaceId,
        agent: AgentRef,
        kind: CallKind,
        work: F,
    ) -> Result<T, CoreError>
    where
        F: FnOnce(CallContext) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
    {
        let mut receiver = self.changes.subscribe();
        let busy_limit = Duration::from_secs(30);
        let mut human_deadline: Option<tokio::time::Instant> = None;
        let mut busy_deadline: Option<tokio::time::Instant> = None;
        let mut attempted_start = false;
        loop {
            let _ = *receiver.borrow_and_update();
            let action = {
                let mut inner = self.lock();
                let now = self.now();
                let owner = match inner.state.spaces.get(&id) {
                    Some(record) => record.lease.owner(),
                    None => return Err(space_not_found_error()),
                };
                if owner != Owner::Agent {
                    let human_wait = Duration::from_secs(u64::from(inner.limits.human_wait_s));
                    if human_wait.is_zero() {
                        return Err(human_in_control_error());
                    }
                    let deadline = match human_deadline {
                        Some(deadline) => deadline,
                        None => {
                            let deadline = tokio::time::Instant::now() + human_wait;
                            human_deadline = Some(deadline);
                            deadline
                        }
                    };
                    if tokio::time::Instant::now() >= deadline {
                        return Err(human_in_control_error());
                    }
                    Action::Wait(deadline)
                } else {
                    human_deadline = None;
                    if let Some(op) = inner.ops.get(&id) {
                        if op.kind == Operation::Delete {
                            return Err(space_not_found_error());
                        }
                        let deadline = match busy_deadline {
                            Some(deadline) => deadline,
                            None => {
                                let deadline = tokio::time::Instant::now() + busy_limit;
                                busy_deadline = Some(deadline);
                                deadline
                            }
                        };
                        if tokio::time::Instant::now() >= deadline {
                            return Err(space_busy_error());
                        }
                        Action::Wait(deadline)
                    } else {
                        busy_deadline = None;
                        let power = inner.runtime.get(&id).map(|runtime| runtime.runtime.power);
                        match power {
                            None | Some(Power::Stopped) => {
                                return Err(space_not_running_error());
                            }
                            Some(Power::Paused) => {
                                let by_person = inner
                                    .state
                                    .spaces
                                    .get(&id)
                                    .is_some_and(|record| record.paused_by_person);
                                if by_person {
                                    return Err(person_paused_error());
                                }
                                if attempted_start {
                                    return Err(space_not_running_error());
                                }
                                Action::StartIdle
                            }
                            Some(Power::Running) => {
                                let epoch = match inner.state.spaces.get_mut(&id) {
                                    Some(record) => {
                                        record.lease.check_call(agent.clone(), kind, now)?
                                    }
                                    None => return Err(space_not_found_error()),
                                };
                                inner.dirty = true;
                                let call_id = inner.next_call_id;
                                inner.next_call_id = inner.next_call_id.wrapping_add(1);
                                let cancelled = CancellationToken::new();
                                inner
                                    .calls
                                    .insert(call_id, running_call(id, cancelled.clone()));
                                Action::Proceed {
                                    epoch,
                                    call_id,
                                    cancelled,
                                }
                            }
                        }
                    }
                }
            };
            match action {
                Action::Wait(deadline) => {
                    tokio::select! {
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
                Action::StartIdle => match self.start(id).await {
                    Ok(handle) => {
                        attempted_start = true;
                        let deadline = match busy_deadline {
                            Some(deadline) => deadline,
                            None => {
                                let deadline = tokio::time::Instant::now() + busy_limit;
                                busy_deadline = Some(deadline);
                                deadline
                            }
                        };
                        let wait = handle.wait();
                        tokio::pin!(wait);
                        let mut start_result = None;
                        let mut owner_changed = false;
                        loop {
                            let _ = *receiver.borrow_and_update();
                            let owner = {
                                let inner = self.lock();
                                inner
                                    .state
                                    .spaces
                                    .get(&id)
                                    .map(|record| record.lease.owner())
                            };
                            if owner != Some(Owner::Agent) {
                                owner_changed = true;
                                break;
                            }
                            if tokio::time::Instant::now() >= deadline {
                                return Err(space_busy_error());
                            }
                            tokio::select! {
                                result = &mut wait => {
                                    start_result = Some(result);
                                    break;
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
                        if owner_changed {
                            continue;
                        }
                        match start_result {
                            Some(Ok(())) => {
                                busy_deadline = None;
                                continue;
                            }
                            Some(Err(error)) => {
                                if owner_is_agent(self, id) {
                                    return Err(error);
                                }
                                continue;
                            }
                            None => return Err(space_busy_error()),
                        }
                    }
                    Err(error) if error.code == ErrorCode::SpaceBusy => {}
                    Err(error) => {
                        if owner_is_agent(self, id) {
                            return Err(error);
                        }
                        continue;
                    }
                },
                Action::Proceed {
                    epoch,
                    call_id,
                    cancelled,
                } => {
                    self.bump();
                    let guard = CallGuard::new(
                        Arc::clone(self),
                        id,
                        call_id,
                        agent.id.clone(),
                        epoch,
                        kind,
                    );
                    let context = CallContext {
                        epoch,
                        cancelled: cancelled.clone(),
                    };
                    let result = tokio::select! {
                        biased;
                        _ = cancelled.cancelled() => {
                            Err(self.cancel_reason(call_id))
                        }
                        result = work(context) => result,
                    };
                    drop(guard);
                    return result;
                }
            }
        }
    }

    fn cancel_reason(&self, call_id: u64) -> CoreError {
        let inner = self.lock();
        match inner
            .calls
            .get(&call_id)
            .and_then(|call| call.error.clone())
        {
            Some(error) => error,
            None => cancel_fallback(),
        }
    }
}

fn owner_is_agent(hub: &Hub, id: SpaceId) -> bool {
    let inner = hub.lock();
    inner
        .state
        .spaces
        .get(&id)
        .is_some_and(|record| record.lease.owner() == Owner::Agent)
}
