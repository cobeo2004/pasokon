//! The steps of one project sync, with one retry when the Mac changes.

use pasokon_core::{CoreError, Limits, SpaceId, check_project_size};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

use super::busy;
use super::cleanup::StageGuard;
use super::errors::{self, StepError};
use super::guest::Guest;
use super::listing::{self, Listing};
use super::pack::Packer;
use super::scan;
use crate::daemon::desktop::call::{Call, Turn};
use crate::daemon::desktop::command::{StopHandle, stop_handle, stop_process};
use crate::daemon::desktop::connection::Connection;
use crate::daemon::desktop::files::host_path;
use crate::daemon::desktop::files::transfer;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SyncArgs {}

/// One sync run with its already held busy guard, connection and stop handle.
pub(crate) struct SyncJob {
    pub(crate) id: SpaceId,
    pub(crate) connection: Connection,
    pub(crate) root: PathBuf,
    pub(crate) source: String,
    pub(crate) limits: Limits,
    pub(crate) busy: Arc<busy::Guard>,
    pub(crate) shared: StopHandle,
    pub(crate) caller_gone: CancellationToken,
    pub(crate) cancelled: CancellationToken,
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
    let stored = call
        .hub
        .workspace_path(id)
        .ok_or_else(errors::no_workspace)?;
    let workspace_id = call.hub.workspace_id(id).ok_or_else(errors::no_workspace)?;
    let root = tokio::task::spawn_blocking(move || host_path::workspace_root(Some(stored)))
        .await
        .map_err(|_| errors::desktop_failed())??;
    let source = listing::sha256_hex(workspace_id.as_bytes());
    let limits = call.hub.lock().limits;
    let busy = busy::acquire(id)?;
    let shared = stop_handle();
    let release_shared = Arc::clone(&shared);
    let release = async move {
        stop_process(&release_shared).await;
    };
    let caller_gone = call.caller_gone.clone();
    call.change_with_release_ctx(
        id,
        Turn::Skip,
        move |connection, cancelled| async move {
            let job = SyncJob {
                id,
                connection,
                root,
                source,
                limits,
                busy,
                shared,
                caller_gone,
                cancelled,
            };
            run_job(&job).await
        },
        release,
    )
    .await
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
    let guest = Guest::new(&job.connection, job.shared.clone(), &job.caller_gone);
    guest
        .begin(&job.source, &stage)
        .await
        .map_err(StepError::Failed)?;
    check_caller(&job.caller_gone)?;
    let list = listing::list_json(&job.source, &listing).map_err(StepError::Failed)?;
    transfer::upload(&job.connection, &stage_path(&stage, "list.json"), list)
        .await
        .map_err(StepError::Failed)?;
    check_caller(&job.caller_gone)?;
    let need = guest
        .compare(&stage, listing.files.len())
        .await
        .map_err(StepError::Failed)?;
    check_caller(&job.caller_gone)?;
    if !need.is_empty() {
        pack_and_upload(job, &listing, &need, &stage).await?;
        guest
            .unpack(&stage, &need)
            .await
            .map_err(StepError::Failed)?;
        check_caller(&job.caller_gone)?;
    }
    if job.caller_gone.is_cancelled() {
        return Err(StepError::Failed(errors::caller_gone_error()));
    }
    if job.cancelled.is_cancelled() {
        std::future::pending::<()>().await;
    }
    let busy_guard = Arc::clone(&job.busy);
    guard.disarm();
    let connection = job.connection.clone();
    let source = job.source.clone();
    let commit_stage = stage.clone();
    let commit_need = need.clone();
    let handle = tokio::spawn(async move {
        let _busy = busy_guard;
        let stop = stop_handle();
        let never = CancellationToken::new();
        let guest = Guest::new(&connection, stop, &never);
        guest.commit(&source, &commit_stage, &commit_need).await
    });
    let commit = match handle.await {
        Ok(result) => result,
        Err(_) => Err(errors::desktop_failed()),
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

async fn pack_and_upload(
    job: &SyncJob,
    listing: &Listing,
    need: &[usize],
    stage: &str,
) -> Result<(), StepError> {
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
                transfer::upload(&job.connection, &path, bytes)
                    .await
                    .map_err(StepError::Failed)?;
                number = number.saturating_add(1);
            }
            None => return Ok(()),
        }
    }
}
