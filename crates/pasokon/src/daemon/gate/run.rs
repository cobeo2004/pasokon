//! Running agent calls against the lease and cancellation.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{AgentRef, CallKind, CoreError, ErrorCode, Owner, Power, SpaceId};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::daemon::hub::{
    Hub, Operation, daemon_not_running_error, human_in_control_error, person_paused_error,
    space_busy_error, space_not_found_error, space_not_running_error,
};

use super::running::{
    CallContext, CallGuard, StartWait, cancel_fallback, running_call, wait_for_start,
};

enum Action {
    Proceed {
        epoch: u64,
        call_id: u64,
        cancelled: CancellationToken,
    },
    StartIdle,
    Wait(tokio::time::Instant),
}

enum Outcome<T> {
    Done(Result<T, CoreError>),
    Cancelled(CoreError),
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
        self.run_call_with_release(id, agent, kind, work, std::future::ready(()))
            .await
    }

    /// Admits an agent call, then releases held input before the guard drops on cancel.
    pub async fn run_call_with_release<T, F, Fut, R>(
        self: &Arc<Self>,
        id: SpaceId,
        agent: AgentRef,
        kind: CallKind,
        work: F,
        release: R,
    ) -> Result<T, CoreError>
    where
        F: FnOnce(CallContext) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
        R: Future<Output = ()>,
    {
        let mut receiver = self.changes.subscribe();
        let busy_limit = Duration::from_secs(30);
        let mut busy_deadline: Option<tokio::time::Instant> = None;
        let mut human_deadline: Option<tokio::time::Instant> = None;
        let mut human_since: Option<tokio::time::Instant> = None;
        let mut attempted_start = false;
        let (epoch, call_id, cancelled) = loop {
            let _ = *receiver.borrow_and_update();
            let action = {
                let mut inner = self.lock();
                if inner.closing {
                    return Err(daemon_not_running_error());
                }
                let now = self.now();
                let instant = tokio::time::Instant::now();
                let owner = match inner.state.spaces.get(&id) {
                    Some(record) => record.lease.owner(),
                    None => return Err(space_not_found_error()),
                };
                if owner != Owner::Agent {
                    human_since.get_or_insert(instant);
                    let human_wait = Duration::from_secs(u64::from(inner.limits.human_wait_s));
                    if human_wait.is_zero() {
                        return Err(human_in_control_error());
                    }
                    let deadline = match human_deadline {
                        Some(deadline) => deadline,
                        None => {
                            let deadline = instant + human_wait;
                            human_deadline = Some(deadline);
                            deadline
                        }
                    };
                    if instant >= deadline {
                        return Err(human_in_control_error());
                    }
                    Action::Wait(deadline)
                } else {
                    if let Some(since) = human_since.take() {
                        let waited = instant.saturating_duration_since(since);
                        if let Some(deadline) = busy_deadline.as_mut() {
                            *deadline += waited;
                        }
                    }
                    human_deadline = None;
                    if let Some(op) = inner.ops.get(&id) {
                        if op.kind == Operation::Delete {
                            return Err(space_not_found_error());
                        }
                        let deadline = *busy_deadline.get_or_insert(instant + busy_limit);
                        if instant >= deadline {
                            return Err(space_busy_error());
                        }
                        Action::Wait(deadline)
                    } else {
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
                Action::StartIdle => {
                    let deadline =
                        *busy_deadline.get_or_insert(tokio::time::Instant::now() + busy_limit);
                    if tokio::time::Instant::now() >= deadline {
                        return Err(space_busy_error());
                    }
                    let starting = self.start(id);
                    tokio::pin!(starting);
                    let started = tokio::select! {
                        result = &mut starting => result,
                        _ = wait_human_takeover(self, id, &mut receiver) => continue,
                        _ = tokio::time::sleep_until(deadline) => return Err(space_busy_error()),
                    };
                    match started {
                        Ok(handle) => {
                            attempted_start = true;
                            match wait_for_start(self, id, handle, &mut receiver, deadline).await? {
                                StartWait::Continued => continue,
                                StartWait::OwnerChanged => continue,
                                StartWait::TimedOut => return Err(space_busy_error()),
                                StartWait::Failed(error) => {
                                    if owner_is_agent(self, id) {
                                        return Err(error);
                                    }
                                    continue;
                                }
                            }
                        }
                        Err(error) if error.code == ErrorCode::SpaceBusy => {}
                        Err(error) => {
                            if owner_is_agent(self, id) {
                                return Err(error);
                            }
                            continue;
                        }
                    }
                }
                Action::Proceed {
                    epoch,
                    call_id,
                    cancelled,
                } => break (epoch, call_id, cancelled),
            }
        };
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
        let outcome = {
            let work = work(context);
            tokio::pin!(work);
            tokio::select! {
                biased;
                _ = cancelled.cancelled() => Outcome::Cancelled(self.cancel_reason(call_id)),
                result = &mut work => Outcome::Done(result),
            }
        };
        match outcome {
            Outcome::Done(result) => {
                drop(guard);
                result
            }
            Outcome::Cancelled(error) => {
                let _ = tokio::time::timeout(Duration::from_millis(400), release).await;
                drop(guard);
                Err(error)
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

async fn wait_human_takeover(hub: &Hub, id: SpaceId, receiver: &mut watch::Receiver<u64>) {
    while owner_is_agent(hub, id) {
        if receiver.changed().await.is_err() {
            return;
        }
    }
}
