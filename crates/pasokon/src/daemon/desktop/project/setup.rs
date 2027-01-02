//! Setting up and starting a project's server.

use std::sync::Arc;

use pasokon_core::{CoreError, Manifest, ReadyUrl};
use serde_json::Value;

use super::answer;
use super::busy;
use super::entry;
use super::job::Job;
use super::outcome::{self, JobAnswer, JobError};
use super::run::JobEnv;
use super::server;
use super::sync::{SyncArgs, SyncJob, sync_with};
use super::workspace;
use crate::daemon::desktop::call::Call;
use crate::daemon::hub::{JobStep, ServerView};
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

pub(crate) async fn project_setup(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _: SyncArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    let resolved = workspace::resolve_agent(&call.hub, id).await?;
    let limits = call.hub.lock().limits;
    let busy = busy::acquire(id)?;
    let env = JobEnv::agent(call, id, &resolved.binding.workspace_id);
    entry::run_setup(env, resolved, busy, limits).await
}

pub(crate) async fn project_start(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _: SyncArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    let resolved = workspace::resolve_agent(&call.hub, id).await?;
    let limits = call.hub.lock().limits;
    let busy = busy::acquire(id)?;
    let env = JobEnv::agent(call, id, &resolved.binding.workspace_id);
    entry::run_start(env, resolved, busy, limits).await
}

impl Job {
    pub(crate) async fn setup(&self, manifest: Manifest) -> Result<JobAnswer, JobError> {
        let sync = sync_with(SyncJob {
            id: self.id,
            serial: self.serial,
            hub: Arc::clone(&self.hub),
            connection: self.connection.clone(),
            root: self.root.clone(),
            workspace: self.workspace.clone(),
            source: self.source.clone(),
            limits: self.limits,
            busy: Arc::clone(&self.busy),
            shared: Arc::clone(&self.step),
            caller_gone: self.caller_gone.clone(),
            gate_cancelled: self.cancelled.clone(),
            replace: false,
            person: self.person,
        })
        .await?;
        let missing = manifest.credentials.clone();
        let mut commands = Vec::new();
        if !manifest.setup.is_empty() {
            self.hub.project_step(self.id, JobStep::Setup, self.serial);
        }
        if let Some(fail) = self.run_commands(&manifest.setup, &mut commands).await? {
            let value = answer::failed(
                "setup",
                Some(sync),
                commands,
                None,
                fail.output.clone(),
                fail.truncated,
                missing,
            );
            let failure = outcome::setup_failure(fail.index, fail.total, fail.cause);
            let output = Some(outcome::output_view(&fail.output, fail.truncated));
            return Ok(JobAnswer {
                value,
                failure: Some(failure),
                output,
            });
        }
        if let Some(start) = manifest.start.as_deref() {
            let url = manifest.ready_url.as_ref().map(ReadyUrl::text);
            self.hub
                .project_step(self.id, JobStep::Starting, self.serial);
            self.finish_start(
                Some(sync),
                commands,
                start,
                manifest.ready_url.as_ref(),
                url,
                missing,
            )
            .await
        } else {
            self.check_caller()?;
            let url = manifest.ready_url.as_ref().map(ReadyUrl::text);
            let stopped = server::stop(&self.connection).await?;
            self.hub.project_set_server(
                self.id,
                stopped.then_some(ServerView {
                    running: false,
                    url,
                }),
                self.serial,
            );
            self.hub.project_setup_succeeded(self.id, self.serial);
            Ok(JobAnswer {
                value: answer::ok(Some(sync), commands, None, missing),
                failure: None,
                output: None,
            })
        }
    }

    pub(crate) async fn start_only(
        &self,
        start: String,
        ready_url: Option<ReadyUrl>,
        missing: Vec<String>,
    ) -> Result<JobAnswer, JobError> {
        let url = ready_url.as_ref().map(ReadyUrl::text);
        self.hub
            .project_step(self.id, JobStep::Starting, self.serial);
        self.finish_start(None, Vec::new(), &start, ready_url.as_ref(), url, missing)
            .await
    }
}
