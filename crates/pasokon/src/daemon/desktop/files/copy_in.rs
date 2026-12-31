//! Copying a host file from the workspace into the desktop.

use std::sync::Arc;

use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::{Call, Turn};
use super::super::errors;
use super::guest_path;
use super::host_dir;
use super::host_path;
use super::transfer;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyInArgs {
    /// The source path on this Mac inside the workspace
    from: String,
    /// The destination path on the desktop
    #[schemars(length(max = guest_path::MAX_PATH_BYTES))]
    to: String,
}

pub(crate) async fn fs_copy_in(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: CopyInArgs = parse_args(raw)?;
    guest_path::validate(&args.to)?;
    let id = resolve_space(call, space).await?;
    let hub = Arc::clone(&call.hub);
    let path = args.to;
    let from = args.from;
    let caller_gone = call.caller_gone.clone();
    call.change(id, Turn::Skip, move |connection| async move {
        let limits = hub.lock().limits;
        let workspace = hub.workspace_path(id);
        let bytes = tokio::task::spawn_blocking(move || {
            let root = host_path::workspace_root(workspace)?;
            let parts = host_path::inside_for_read(&root, &from)?;
            host_dir::read_file(&root, &parts, limits)
        })
        .await
        .map_err(|_| errors::desktop_failed())??;
        if caller_gone.is_cancelled() {
            return Err(errors::caller_gone_error());
        }
        let size = transfer::upload(&connection, &path, bytes).await?;
        Ok(json!({"size": size}))
    })
    .await
}
