//! Setting up and starting a project's server.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cua_spacesd_client::{Error as ClientError, FileAccess, pb};
use pasokon_core::{CoreError, Limits, Manifest, ReadyUrl, SpaceId};

use super::answer;
use super::busy;
use super::errors;
use super::job::Job;
use super::listing;
use super::manifest_file;
use super::server;
use super::sync::{SyncArgs, SyncJob, sync_with};
use crate::daemon::desktop::call::{Call, Turn};
use crate::daemon::desktop::command::{StopHandle, stop_handle, stop_process};
use crate::daemon::desktop::connection::Connection;
use crate::daemon::desktop::files::host_path;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

struct Prepared {
    id: SpaceId,
    root: PathBuf,
    source: String,
    limits: Limits,
    busy: Arc<busy::Guard>,
}

async fn prepare(call: &Call, space: &SpaceSpec) -> Result<Prepared, CoreError> {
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
    Ok(Prepared {
        id,
        root,
        source,
        limits,
        busy,
    })
}

pub(crate) async fn project_setup(
    call: &Call,
    space: &SpaceSpec,
    raw: serde_json::Value,
) -> Result<serde_json::Value, CoreError> {
    let _: SyncArgs = parse_args(raw)?;
    let prepared = prepare(call, space).await?;
    let (step, server_stop, ready, release) = channels();
    let caller_gone = call.caller_gone.clone();
    call.change_with_release_ctx(
        prepared.id,
        Turn::Skip,
        move |connection, cancelled| async move {
            let job = Job {
                id: prepared.id,
                connection,
                root: prepared.root,
                source: prepared.source,
                limits: prepared.limits,
                busy: prepared.busy,
                step,
                server_stop,
                ready,
                caller_gone,
                cancelled,
            };
            let manifest = match manifest_file::read(&job.root).await? {
                Some(manifest) => manifest,
                None => return Err(errors::no_manifest()),
            };
            job.setup(manifest).await
        },
        release,
    )
    .await
}

pub(crate) async fn project_start(
    call: &Call,
    space: &SpaceSpec,
    raw: serde_json::Value,
) -> Result<serde_json::Value, CoreError> {
    let _: SyncArgs = parse_args(raw)?;
    let prepared = prepare(call, space).await?;
    let (step, server_stop, ready, release) = channels();
    let caller_gone = call.caller_gone.clone();
    call.change_with_release_ctx(
        prepared.id,
        Turn::Skip,
        move |connection, cancelled| async move {
            let job = Job {
                id: prepared.id,
                connection,
                root: prepared.root,
                source: prepared.source,
                limits: prepared.limits,
                busy: prepared.busy,
                step,
                server_stop,
                ready,
                caller_gone,
                cancelled,
            };
            let manifest = match manifest_file::read(&job.root).await? {
                Some(manifest) => manifest,
                None => return Err(errors::no_start_command()),
            };
            let Some(start) = manifest.start.clone() else {
                return Err(errors::no_start_command());
            };
            if !synced(&job.connection).await? {
                return Err(errors::not_copied());
            };
            job.start_only(start, manifest.ready_url, manifest.credentials)
                .await
        },
        release,
    )
    .await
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

impl Job {
    async fn setup(&self, manifest: Manifest) -> Result<serde_json::Value, CoreError> {
        let sync = sync_with(SyncJob {
            id: self.id,
            connection: self.connection.clone(),
            root: self.root.clone(),
            source: self.source.clone(),
            limits: self.limits,
            busy: Arc::clone(&self.busy),
            shared: Arc::clone(&self.step),
            caller_gone: self.caller_gone.clone(),
            cancelled: self.cancelled.clone(),
        })
        .await?;
        let sync = Some(sync);
        let missing = manifest.credentials.clone();
        let mut commands = Vec::new();
        if let Some((output, truncated)) = self.run_commands(&manifest.setup, &mut commands).await?
        {
            return Ok(answer::failed(
                "setup", sync, commands, None, output, truncated, missing,
            ));
        }
        if let Some(start) = manifest.start.as_deref() {
            let url = manifest.ready_url.as_ref().map(ReadyUrl::text);
            self.finish_start(
                sync,
                commands,
                start,
                manifest.ready_url.as_ref(),
                url,
                missing,
            )
            .await
        } else {
            self.check_caller()?;
            server::stop(&self.connection).await?;
            Ok(answer::ok(sync, commands, None, missing))
        }
    }

    async fn start_only(
        &self,
        start: String,
        ready_url: Option<ReadyUrl>,
        missing: Vec<String>,
    ) -> Result<serde_json::Value, CoreError> {
        let url = ready_url.as_ref().map(ReadyUrl::text);
        self.finish_start(None, Vec::new(), &start, ready_url.as_ref(), url, missing)
            .await
    }
}

async fn synced(connection: &Connection) -> Result<bool, CoreError> {
    for (path, kind) in [
        ("/workspace", pb::FileType::Directory),
        ("/workspace/.pasokon", pb::FileType::Directory),
        ("/workspace/.pasokon/synced.json", pb::FileType::File),
    ] {
        if path_kind(connection, path).await? != Some(kind) {
            return Ok(false);
        }
    }
    Ok(true)
}

async fn path_kind(
    connection: &Connection,
    path: &'static str,
) -> Result<Option<pb::FileType>, CoreError> {
    let client = connection.client().clone();
    let limit = connection.timeouts().request;
    let result = connection
        .request_client(limit, || async move {
            client.stat_with(path, true, &FileAccess::default()).await
        })
        .await;
    match result {
        Ok(entry) => Ok(pb::FileType::try_from(entry.r#type).ok()),
        Err(ClientError::PathNotFound(_)) => Ok(None),
        Err(error) => Err(connection.fail(error)),
    }
}
