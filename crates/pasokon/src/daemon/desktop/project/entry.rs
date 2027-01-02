//! Starting project jobs for sync, setup and start with their stop handles.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use pasokon_core::{CoreError, Limits, Manifest};
use serde_json::Value;

use super::busy;
use super::errors;
use super::guest::{Guest, Holds};
use super::job::Job;
use super::manifest_file;
use super::outcome::{JobAnswer, JobError, manifest_failure};
use super::run::{JobAccess, JobEnv};
use super::sync::{SyncJob, sync_with};
use super::workspace::Resolved;
use crate::daemon::desktop::command::{StopHandle, stop_handle, stop_process};

/// Runs one sync job and returns its answer.
pub(crate) async fn run_sync(
    env: JobEnv,
    resolved: Resolved,
    replace: bool,
    busy: Arc<busy::Guard>,
    limits: Limits,
) -> Result<Value, CoreError> {
    let accept = env.accept.clone();
    let shared = stop_handle();
    let release_shared = Arc::clone(&shared);
    let release = async move {
        stop_process(&release_shared).await;
    };
    let Resolved {
        binding,
        root,
        source,
    } = resolved;
    let result = env
        .run(release, move |access| async move {
            let job = SyncJob {
                id: access.id,
                serial: access.serial,
                hub: Arc::clone(&access.hub),
                connection: access.connection.clone(),
                root,
                workspace: binding,
                source,
                limits,
                busy,
                shared,
                caller_gone: access.token.clone(),
                gate_cancelled: access.gate_cancelled.clone(),
                replace,
                person: access.person,
            };
            let value = sync_with(job).await?;
            Ok(JobAnswer {
                value,
                failure: None,
                output: None,
            })
        })
        .await;
    if let Err(error) = &result {
        accept.refuse(error);
    }
    result
}

/// Runs one setup job and returns its answer.
pub(crate) async fn run_setup(
    env: JobEnv,
    resolved: Resolved,
    busy: Arc<busy::Guard>,
    limits: Limits,
) -> Result<Value, CoreError> {
    let accept = env.accept.clone();
    let (step, server_stop, ready, release) = channels();
    let Resolved {
        binding,
        root,
        source,
    } = resolved;
    let result = env
        .run(release, move |access| async move {
            let job = job_from(
                access,
                JobInputs {
                    root,
                    workspace: binding,
                    source,
                    limits,
                    busy,
                    step,
                    server_stop,
                    ready,
                },
            );
            let manifest = read_manifest(&job.root, errors::no_manifest()).await?;
            job.setup(manifest).await
        })
        .await;
    if let Err(error) = &result {
        accept.refuse(error);
    }
    result
}

/// Runs one start job and returns its answer.
pub(crate) async fn run_start(
    env: JobEnv,
    resolved: Resolved,
    busy: Arc<busy::Guard>,
    limits: Limits,
) -> Result<Value, CoreError> {
    let accept = env.accept.clone();
    let (step, server_stop, ready, release) = channels();
    let Resolved {
        binding,
        root,
        source,
    } = resolved;
    let result = env
        .run(release, move |access| async move {
            let job = job_from(
                access,
                JobInputs {
                    root,
                    workspace: binding,
                    source,
                    limits,
                    busy,
                    step,
                    server_stop,
                    ready,
                },
            );
            let manifest = read_manifest(&job.root, errors::no_start_command()).await?;
            let Some(start) = manifest.start.clone() else {
                return Err(errors::no_start_command().into());
            };
            let guest = Guest::new(
                &job.connection,
                job.step.clone(),
                &job.caller_gone,
                job.person,
            );
            match guest.holds(&job.source).await? {
                Holds::Ours => {}
                Holds::Other => return Err(errors::other_project(job.person).into()),
                Holds::Nothing => return Err(errors::not_copied(job.person).into()),
            }
            job.start_only(start, manifest.ready_url, manifest.credentials)
                .await
        })
        .await;
    if let Err(error) = &result {
        accept.refuse(error);
    }
    result
}

struct JobInputs {
    root: std::path::PathBuf,
    workspace: pasokon_core::Binding,
    source: String,
    limits: Limits,
    busy: Arc<busy::Guard>,
    step: StopHandle,
    server_stop: StopHandle,
    ready: Arc<AtomicBool>,
}

impl std::fmt::Debug for JobInputs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JobInputs([private])")
    }
}

fn job_from(access: JobAccess, inputs: JobInputs) -> Job {
    Job {
        id: access.id,
        serial: access.serial,
        hub: Arc::clone(&access.hub),
        connection: access.connection,
        root: inputs.root,
        workspace: inputs.workspace,
        source: inputs.source,
        limits: inputs.limits,
        busy: inputs.busy,
        step: inputs.step,
        server_stop: inputs.server_stop,
        ready: inputs.ready,
        caller_gone: access.token,
        cancelled: access.gate_cancelled,
        person: access.person,
    }
}

async fn read_manifest(root: &Path, missing: CoreError) -> Result<Manifest, JobError> {
    match manifest_file::read_detailed(root).await {
        Ok(Some(manifest)) => Ok(manifest),
        Ok(None) => Err(missing.into()),
        Err(problem) => Err(JobError {
            error: problem.core_error(),
            failure: Some(manifest_failure(problem.details())),
            output: None,
        }),
    }
}

fn channels() -> (
    StopHandle,
    StopHandle,
    Arc<AtomicBool>,
    impl std::future::Future<Output = ()>,
) {
    let step = stop_handle();
    let server_stop = stop_handle();
    let ready = Arc::new(AtomicBool::new(false));
    let release_step = Arc::clone(&step);
    let release_server = Arc::clone(&server_stop);
    let release_ready = Arc::clone(&ready);
    let release = async move {
        if release_ready.load(Ordering::SeqCst) {
            return;
        }
        let step_future = stop_process(&release_step);
        let server_future = stop_process(&release_server);
        tokio::join!(step_future, server_future);
    };
    (step, server_stop, ready, release)
}
