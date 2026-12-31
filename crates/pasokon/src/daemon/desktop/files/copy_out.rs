//! Copying a desktop file out into the workspace folder.

use cua_spacesd_client::{DownloadOptions, pb};
use pasokon_core::{CoreError, check_file_size};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::guest_path;
use super::host_path;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyOutArgs {
    from: String,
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
    let limits = call.hub.lock().limits;
    let workspace = call.hub.workspace_path(id);
    let target = host_path::resolve_out(workspace, args.to).await?;
    let from = args.from;
    call.read(id, move |connection| async move {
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
        let options = DownloadOptions {
            length: entry.size,
            ..Default::default()
        };
        let transfer = connection.timeouts().transfer;
        let client = connection.client().clone();
        let result = connection
            .request_file(transfer, || async move {
                client
                    .download_under(&from, &target.workspace, &target.rel, options)
                    .await
            })
            .await?;
        Ok(json!({"size": result.size}))
    })
    .await
}
