//! Copying a host file from the workspace into the desktop.

use cua_spacesd_client::{UploadOptions, pb};
use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::{Call, Turn};
use super::guest_path;
use super::host_path;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyInArgs {
    from: String,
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
    let limits = call.hub.lock().limits;
    let workspace = call.hub.workspace_path(id);
    let bytes = host_path::read_in(workspace, args.from, limits).await?;
    let path = args.to;
    call.change(id, Turn::Skip, move |connection| async move {
        let options = UploadOptions {
            mode: pb::WriteMode::Overwrite,
            create_parents: true,
            ..Default::default()
        };
        let transfer = connection.timeouts().transfer;
        let client = connection.client().clone();
        let uploaded = connection
            .request_file(transfer, || async move {
                client.upload(&path, bytes, options).await
            })
            .await?;
        Ok(json!({"size": uploaded.size}))
    })
    .await
}
