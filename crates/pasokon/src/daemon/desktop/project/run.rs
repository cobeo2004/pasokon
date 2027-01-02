//! Running one project job under the gate with its token and registration.

use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use pasokon_core::{Actor, CallKind, CoreError, ErrorCode, SpaceId};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::errors;
use super::outcome::{JobAnswer, JobError, failure_from_error};
use crate::daemon::desktop::Connections;
use crate::daemon::desktop::call::Call;
use crate::daemon::desktop::connection::Connection;
use crate::daemon::hub::{Hub, JobBy};

type AcceptReply = Result<(), CoreError>;
type AcceptSlot = Option<oneshot::Sender<AcceptReply>>;

/// Tells an operator route whether its job was let in or refused before that.
#[derive(Clone)]
pub(crate) struct Accept {
    sender: Arc<Mutex<AcceptSlot>>,
    /// For a person's route: after the route stopped listening, refused errors become failures.
    late: Option<(Arc<Hub>, SpaceId)>,
}

impl Accept {
    pub(crate) fn person(
        hub: &Arc<Hub>,
        id: SpaceId,
        sender: oneshot::Sender<AcceptReply>,
    ) -> Self {
        Self {
            sender: Arc::new(Mutex::new(Some(sender))),
            late: Some((Arc::clone(hub), id)),
        }
    }

    pub(crate) fn none() -> Self {
        Self {
            sender: Arc::new(Mutex::new(None)),
            late: None,
        }
    }

    fn take(&self) -> Option<oneshot::Sender<AcceptReply>> {
        let mut guard = match self.sender.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.take()
    }

    pub(crate) fn ok(&self) {
        if let Some(sender) = self.take() {
            let _ = sender.send(Ok(()));
        }
    }

    pub(crate) fn refuse(&self, error: &CoreError) {
        let Some(sender) = self.take() else {
            return;
        };
        // A sender that cannot deliver means the route already answered `{}` after its wait.
        if sender.send(Err(error.clone())).is_err()
            && let Some((hub, id)) = &self.late
        {
            hub.project_failure_only(*id, failure_from_error(error), None);
        }
    }
}

/// Everything needed to admit and run one project job.
pub(crate) struct JobEnv {
    pub(crate) hub: Arc<Hub>,
    pub(crate) connections: Arc<Connections>,
    pub(crate) id: SpaceId,
    pub(crate) actor: Actor,
    pub(crate) by: JobBy,
    pub(crate) caller_gone: CancellationToken,
    pub(crate) expected_epoch: Option<u64>,
    pub(crate) accept: Accept,
    /// The workspace an agent's call resolved before it waited to be let in.
    pub(crate) workspace_id: Option<String>,
}

impl JobEnv {
    /// Builds an agent tool's job environment from its call.
    pub(crate) fn agent(call: &Call, id: SpaceId, workspace_id: &str) -> Self {
        Self {
            hub: Arc::clone(&call.hub),
            connections: Arc::clone(&call.connections),
            id,
            actor: Actor::Agent(call.agent.clone()),
            by: JobBy::Agent,
            caller_gone: call.caller_gone.clone(),
            expected_epoch: call.expected_epoch,
            accept: Accept::none(),
            workspace_id: Some(workspace_id.to_string()),
        }
    }

    /// Builds a person route's job environment.
    pub(crate) fn person(
        hub: &Arc<Hub>,
        connections: &Arc<Connections>,
        id: SpaceId,
        epoch: u64,
        accept: Accept,
    ) -> Self {
        Self {
            hub: Arc::clone(hub),
            connections: Arc::clone(connections),
            id,
            actor: Actor::Person,
            by: JobBy::Person,
            caller_gone: CancellationToken::new(),
            expected_epoch: Some(epoch),
            accept,
            workspace_id: None,
        }
    }

    /// Admits the job under the gate, registers it, runs its work and records its outcome.
    pub(crate) async fn run<F, Fut, R>(
        self,
        release: R,
        work: F,
    ) -> Result<serde_json::Value, CoreError>
    where
        F: FnOnce(JobAccess) -> Fut,
        Fut: Future<Output = Result<JobAnswer, JobError>>,
        R: Future<Output = ()>,
    {
        let JobEnv {
            hub,
            connections,
            id,
            actor,
            by,
            caller_gone,
            expected_epoch,
            accept,
            workspace_id,
        } = self;
        let outer_hub = Arc::clone(&hub);
        let token = caller_gone.child_token();
        let work_token = token.clone();
        let registered = Arc::new(AtomicBool::new(false));
        let registered_work = Arc::clone(&registered);
        let hub_work = Arc::clone(&hub);
        let connections_work = Arc::clone(&connections);
        let caller_work = caller_gone.clone();
        let accept_work = accept.clone();
        let result = hub
            .run_call_with_release(
                id,
                actor,
                CallKind::Change,
                expected_epoch,
                move |context| async move {
                    let connection = connections_work.acquire(id).await?;
                    if caller_work.is_cancelled() {
                        return Err(errors::caller_gone_error());
                    }
                    if let Some(workspace_id) = &workspace_id {
                        hub_work.project_same_workspace(id, workspace_id)?;
                    }
                    let guard = hub_work.begin_project_job(id, by, work_token.clone());
                    let serial = guard.serial();
                    registered_work.store(true, Ordering::SeqCst);
                    accept_work.ok();
                    let access = JobAccess {
                        hub: Arc::clone(&hub_work),
                        id,
                        token: work_token.clone(),
                        connection,
                        person: by == JobBy::Person,
                        gate_cancelled: context.cancelled,
                        serial,
                    };
                    match work(access).await {
                        Ok(answer) => {
                            let cancelled = caller_work.is_cancelled() || work_token.is_cancelled();
                            if cancelled {
                                guard.finish(None, None);
                            } else {
                                guard.finish(answer.failure, answer.output);
                            }
                            Ok(answer.value)
                        }
                        Err(error) => {
                            let mapped = map_job_error(error, &caller_work, &work_token, by);
                            guard.finish(mapped.failure, mapped.output);
                            Err(mapped.error)
                        }
                    }
                },
                release,
            )
            .await;
        if let Err(error) = &result {
            if !registered.load(Ordering::SeqCst) {
                accept.refuse(error);
            } else if by == JobBy::Person && error.code == ErrorCode::HumanInControl {
                outer_hub.project_failure_only(id, failure_from_error(error), None);
            }
        }
        result
    }
}

/// What a job's work gets after admission and registration.
#[derive(Clone)]
pub(crate) struct JobAccess {
    pub(crate) hub: Arc<Hub>,
    pub(crate) id: SpaceId,
    pub(crate) token: CancellationToken,
    pub(crate) connection: Connection,
    pub(crate) person: bool,
    pub(crate) gate_cancelled: CancellationToken,
    pub(crate) serial: u64,
}

impl fmt::Debug for JobAccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobAccess")
            .field("id", &self.id)
            .field("token", &self.token)
            .field("connection", &"[private]")
            .field("person", &self.person)
            .finish_non_exhaustive()
    }
}

fn map_job_error(
    mut error: JobError,
    caller_gone: &CancellationToken,
    job_token: &CancellationToken,
    by: JobBy,
) -> JobError {
    let caller_lost = caller_gone.is_cancelled();
    let person_cancelled = !caller_lost && job_token.is_cancelled();
    if caller_lost || person_cancelled {
        error.failure = None;
        error.output = None;
        if person_cancelled && by == JobBy::Agent {
            error.error = errors::person_cancelled();
        }
        return error;
    }
    if error.error.code == ErrorCode::HumanInControl {
        if by == JobBy::Agent {
            error.failure = None;
            error.output = None;
        } else if error.failure.is_none() {
            error.failure = Some(failure_from_error(&error.error));
        }
        return error;
    }
    if error.failure.is_none() {
        error.failure = Some(failure_from_error(&error.error));
    }
    error
}
