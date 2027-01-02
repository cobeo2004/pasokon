//! The steps of one project sync, with one retry when the Mac changes.

use std::path::PathBuf;
use std::sync::Arc;

use pasokon_core::{Binding, CoreError, Limits, SpaceId, check_project_size};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::busy;
use super::cleanup::StageGuard;
use super::entry;
use super::errors::{self, StepError};
use super::guest::Guest;
use super::listing::{self, Listing};
use super::pack::Packer;
use super::run::JobEnv;
use super::scan;
use super::workspace;
use crate::daemon::desktop::call::Call;
use crate::daemon::desktop::command::{StopHandle, stop_handle};
use crate::daemon::desktop::connection::Connection;
use crate::daemon::desktop::files::transfer;
use crate::daemon::hub::{Hub, JobStep};
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SyncArgs {}

/// One sync run with its already held busy guard, connection and stop handle.
pub(crate) struct SyncJob {
    pub(crate) id: SpaceId,
    pub(crate) serial: u64,
    pub(crate) hub: Arc<Hub>,
    pub(crate) connection: Connection,
    pub(crate) root: PathBuf,
    pub(crate) workspace: Binding,
    pub(crate) source: String,
    pub(crate) limits: Limits,
    pub(crate) busy: Arc<busy::Guard>,
    pub(crate) shared: StopHandle,
    pub(crate) caller_gone: CancellationToken,
    pub(crate) gate_cancelled: CancellationToken,
    pub(crate) replace: bool,
    pub(crate) person: bool,
}

pub(crate) async fn sync_with(job: SyncJob) -> Result<Value, CoreError> {
    run_job(&job).await
}

fn check_caller(token: &CancellationToken) -> Result<(), StepError> {
    if token.is_cancelled() {
        return Err(StepError::Failed(errors::caller_gone_error()));
    }
    Ok(())
}

fn stage_path(stage: &str, rest: &str) -> String {
    format!("/workspace/.pasokon/stage-{stage}/{rest}")
}

pub(crate) async fn project_sync(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _args: SyncArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    let resolved = workspace::resolve_agent(&call.hub, id).await?;
    let limits = call.hub.lock().limits;
    let busy = busy::acquire(id)?;
    let env = JobEnv::agent(call, id, &resolved.binding.workspace_id);
    entry::run_sync(env, resolved, true, busy, limits).await
}

async fn run_job(job: &SyncJob) -> Result<Value, CoreError> {
    let mut attempt = 0u8;
    loop {
        match attempt_once(job).await {
            Ok(value) => return Ok(value),
            Err(StepError::Changed) if attempt == 0 => attempt = 1,
            Err(StepError::Changed) => return Err(errors::kept_changing()),
            Err(StepError::Failed(error)) => return Err(error),
        }
    }
}

async fn attempt_once(job: &SyncJob) -> Result<Value, StepError> {
    job.hub.project_step(job.id, JobStep::Checking, job.serial);
    let root = job.root.clone();
    let scan = tokio::task::spawn_blocking(move || scan::scan(&root))
        .await
        .map_err(|_| StepError::Failed(errors::desktop_failed()))??;
    check_project_size(scan.file_count, scan.file_bytes, scan.more, &job.limits)
        .map_err(StepError::Failed)?;
    let root = job.root.clone();
    let limits = job.limits;
    let listing = tokio::task::spawn_blocking(move || listing::build(&root, scan, &limits))
        .await
        .map_err(|_| StepError::Failed(errors::desktop_failed()))??;
    check_caller(&job.caller_gone)?;
    let stage = format!("{:016x}", getrandom::u64().unwrap_or_default());
    let mut guard = StageGuard::new(&stage, &job.connection, job.id);
    let guest = Guest::new(
        &job.connection,
        job.shared.clone(),
        &job.caller_gone,
        job.person,
    );
    guest
        .begin(&job.source, &stage, job.replace)
        .await
        .map_err(StepError::Failed)?;
    check_caller(&job.caller_gone)?;
    let list = listing::list_json(&job.source, &listing).map_err(StepError::Failed)?;
    upload(job, &stage_path(&stage, "list.json"), list).await?;
    check_caller(&job.caller_gone)?;
    let need = guest
        .compare(&stage, listing.files.len())
        .await
        .map_err(StepError::Failed)?;
    check_caller(&job.caller_gone)?;
    if !need.is_empty() {
        job.hub
            .project_copying(job.id, need.len() as u64, job.serial);
        pack_and_upload(job, &listing, &need, &stage).await?;
        guest
            .unpack(&stage, &need)
            .await
            .map_err(StepError::Failed)?;
        check_caller(&job.caller_gone)?;
    }
    if job.gate_cancelled.is_cancelled() {
        std::future::pending::<()>().await;
    }
    let busy_guard = Arc::clone(&job.busy);
    guard.disarm();
    // The commit carries this job's serial. Cancel or Take Control ends the job without changing
    // the serial, so a late commit is still recorded; only a new job or a clear raises it, and a
    // new job cannot begin while this commit runs because the commit holds the busy place.
    let serial = job.serial;
    let connection = job.connection.clone();
    let source = job.source.clone();
    let commit_stage = stage.clone();
    let commit_need = need.clone();
    let hub = Arc::clone(&job.hub);
    let workspace = job.workspace.clone();
    let workspace_id = job.workspace.workspace_id.clone();
    let failed_workspace_id = workspace_id.clone();
    let id = job.id;
    let replace = job.replace;
    let person = job.person;
    let files = listing.files.len() as u64;
    let bytes = listing.bytes;
    hub.project_committing(id, serial, true);
    let handle = tokio::spawn(async move {
        let _busy = busy_guard;
        let stop = stop_handle();
        let never = CancellationToken::new();
        let guest = Guest::new(&connection, stop, &never, person);
        let committed = guest
            .commit(&source, &commit_stage, &commit_need, replace)
            .await;
        let result = match committed {
            Ok(result) => {
                hub.project_commit_success(
                    id,
                    crate::daemon::hub::CommitReport {
                        workspace,
                        files,
                        bytes,
                        changed: result.changed,
                        removed: result.removed,
                        serial,
                    },
                );
                Ok(result)
            }
            Err(error) => {
                let refused = errors::is_other_project(&error);
                hub.project_commit_failed(id, &workspace_id, serial, refused);
                Err(error)
            }
        };
        hub.project_committing(id, serial, false);
        result
    });
    let commit = match handle.await {
        Ok(result) => result,
        Err(_) => {
            job.hub
                .project_commit_failed(job.id, &failed_workspace_id, job.serial, false);
            Err(errors::desktop_failed())
        }
    }
    .map_err(StepError::Failed)?;
    Ok(json!({
        "path": "/workspace",
        "files": listing.files.len(),
        "bytes": listing.bytes,
        "changed": commit.changed,
        "removed": commit.removed,
        "skippedSecrets": listing.skipped_secrets,
        "skippedLinks": listing.skipped_links,
    }))
}

async fn upload(job: &SyncJob, path: &str, bytes: Vec<u8>) -> Result<(), StepError> {
    let send = transfer::upload(&job.connection, path, bytes);
    tokio::pin!(send);
    let outcome = tokio::select! {
        biased;
        _ = job.caller_gone.cancelled() => return Err(StepError::Failed(errors::caller_gone_error())),
        outcome = &mut send => outcome,
    };
    outcome.map(|_| ()).map_err(StepError::Failed)
}

async fn pack_and_upload(
    job: &SyncJob,
    listing: &Listing,
    need: &[usize],
    stage: &str,
) -> Result<(), StepError> {
    let total = need.len() as u64;
    let mut packer =
        Some(Packer::new(job.root.clone(), &listing.files, need).map_err(StepError::Failed)?);
    let mut number = 0u32;
    loop {
        check_caller(&job.caller_gone)?;
        let Some(mut current) = packer.take() else {
            return Err(StepError::Failed(errors::desktop_failed()));
        };
        let (restored, next) = tokio::task::spawn_blocking(move || {
            let outcome = current.next_part();
            (current, outcome)
        })
        .await
        .map_err(|_| StepError::Failed(errors::desktop_failed()))?;
        packer = Some(restored);
        match next? {
            Some(bytes) => {
                let path = stage_path(stage, &format!("parts/{number:04}"));
                upload(job, &path, bytes).await?;
                number = number.saturating_add(1);
                let done = packer.as_ref().map_or(0, |packer| packer.files_done()) as u64;
                job.hub
                    .project_copy_progress(job.id, done, total, job.serial);
            }
            None => return Ok(()),
        }
    }
}
