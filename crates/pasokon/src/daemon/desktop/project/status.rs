//! Showing a project's manifest and server, and stopping the server.

use std::sync::Arc;

use pasokon_core::CoreError;
use serde_json::{Value, json};

use super::answer;
use super::busy;
use super::manifest_file::{self, Problem};
use super::server;
use super::sync::SyncArgs;
use crate::daemon::desktop::call::{Call, Turn};
use crate::daemon::desktop::files::host_path;
use crate::daemon::hub::ServerView;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

pub(crate) async fn project_status(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _: SyncArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    let (binding, synced) = call.hub.project_space_state(id)?;
    let stored = binding
        .map(|binding| binding.path)
        .or_else(|| synced.map(|synced| synced.workspace.path));
    let root = match stored {
        Some(stored) => {
            let resolved =
                tokio::task::spawn_blocking(move || host_path::workspace_root(Some(stored))).await;
            match resolved {
                Ok(Ok(root)) => Some(root),
                _ => None,
            }
        }
        None => None,
    };
    call.read(id, move |connection| async move {
        let manifest = match root {
            Some(root) => manifest_file::read_detailed(&root).await,
            None => Ok(None),
        };
        let (kind, details, preview_port, url) = match manifest {
            Ok(Some(manifest)) => (
                "ok",
                Vec::new(),
                manifest.preview_port,
                manifest.ready_url.map(|url| url.text()),
            ),
            Ok(None) => ("none", Vec::new(), None, None),
            Err(Problem::Unreadable) => (
                "invalid",
                vec![manifest_file::UNREADABLE.to_string()],
                None,
                None,
            ),
            Err(Problem::Invalid(details)) => ("invalid", details, None, None),
        };
        let (server_json, output, truncated) = match server::find_info(&connection).await? {
            Some(found) => {
                let (text, truncated) = server::output(&connection, &found).await;
                (Some(answer::server_json(found.state, url)), text, truncated)
            }
            None => (None, String::new(), false),
        };
        Ok(json!({
            "manifest": kind,
            "details": details,
            "previewPort": preview_port,
            "server": server_json,
            "output": output,
            "truncated": truncated,
        }))
    })
    .await
}

pub(crate) async fn project_stop(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _: SyncArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    let busy = busy::acquire(id)?;
    let hub = Arc::clone(&call.hub);
    call.change(id, Turn::Skip, move |connection| async move {
        let _busy = busy;
        let stopped = server::stop(&connection).await?;
        let (_, url) = hub.project_manifest_live(id);
        if stopped {
            let serial = hub.project_raise_serial(id);
            hub.project_set_server(
                id,
                Some(ServerView {
                    running: false,
                    url,
                }),
                serial,
            );
        } else {
            let serial = hub.project_job_serial(id);
            hub.project_set_server(id, None, serial);
        }
        Ok(json!({"stopped": stopped}))
    })
    .await
}
