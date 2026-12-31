//! Copying a desktop file out into the workspace folder.

use std::sync::Arc;

use cua_spacesd_client::pb;
use pasokon_core::{CoreError, check_file_size};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::guest_path;
use super::host_dir;
use super::host_path;
use super::transfer;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyOutArgs {
    /// The source path on the desktop
    #[schemars(length(max = guest_path::MAX_PATH_BYTES))]
    from: String,
    /// The destination path on this Mac inside the workspace
    to: String,
}

pub(crate) async fn fs_copy_out(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: CopyOutArgs = parse_args(raw)?;
    guest_path::validate(&args.from)?;
    if args.to.ends_with('/') {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    let hub = Arc::clone(&call.hub);
    let caller_gone = call.caller_gone.clone();
    let from = args.from;
    let to = args.to;
    call.read(id, move |connection| async move {
        let limits = hub.lock().limits;
        let stored = hub.workspace_path(id);
        let first_stored = stored.clone();
        let hook_to = to.clone();
        let (root, parts) = tokio::task::spawn_blocking(move || {
            let root = host_path::workspace_root(stored)?;
            let parts = host_path::inside_for_write(&root, &hook_to)?;
            host_dir::check_free(&root, &parts)?;
            Ok::<_, CoreError>((root, parts))
        })
        .await
        .map_err(|_| errors::desktop_failed())??;
        let request = connection.timeouts().request;
        let entry = connection
            .request_file(request, || connection.client().stat(&from))
            .await?;
        match pb::FileType::try_from(entry.r#type) {
            Ok(pb::FileType::Directory) => return Err(errors::is_folder()),
            Ok(pb::FileType::File) | Ok(pb::FileType::Unspecified) => {}
            _ => return Err(errors::desktop_failed()),
        }
        check_file_size(entry.size, &limits)?;
        let bytes = transfer::download(&connection, &from, limits).await?;
        if caller_gone.is_cancelled() {
            return Err(errors::caller_gone_error());
        }
        let second = hub.workspace_path(id);
        if second != first_stored {
            return Err(errors::path_not_allowed());
        }
        let written =
            tokio::task::spawn_blocking(move || host_dir::write_new(&root, &parts, &bytes))
                .await
                .map_err(|_| errors::desktop_failed())??;
        Ok(json!({"size": written}))
    })
    .await
}
