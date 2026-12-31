//! Writing a file on the desktop.

use base64::Engine as _;
use cua_spacesd_client::{UploadOptions, pb};
use pasokon_core::{CoreError, Limits, check_file_size};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::{Call, Turn};
use super::super::errors;
use super::guest_path;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_CONTENT_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    path: String,
    content: String,
    #[serde(default)]
    encoding: Option<String>,
}

pub(crate) async fn fs_write(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: WriteArgs = parse_args(raw)?;
    guest_path::validate(&args.path)?;
    let bytes = match args.encoding.as_deref().unwrap_or("utf8") {
        "utf8" => args.content.into_bytes(),
        "base64" => base64::engine::general_purpose::STANDARD
            .decode(args.content.as_bytes())
            .map_err(|_| errors::invalid_input())?,
        _ => return Err(errors::invalid_input()),
    };
    let limits = call.hub.lock().limits;
    let max = limits.max_file_bytes.min(MAX_CONTENT_BYTES);
    let effective = Limits {
        max_file_bytes: max,
        ..limits
    };
    check_file_size(bytes.len() as u64, &effective)?;
    let id = resolve_space(call, space).await?;
    let path = args.path;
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
