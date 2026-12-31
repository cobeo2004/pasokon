//! Reading a file from the desktop.

use base64::Engine as _;
use cua_spacesd_client::pb;
use pasokon_core::{CoreError, Limits, check_file_size};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::guest_path;
use super::transfer;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_CONTENT_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadArgs {
    /// The absolute path on the desktop, at most 4096 bytes
    #[schemars(length(max = guest_path::MAX_PATH_BYTES))]
    path: String,
}

pub(crate) async fn fs_read(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: ReadArgs = parse_args(raw)?;
    guest_path::validate(&args.path)?;
    let limits = call.hub.lock().limits;
    let max = limits.max_file_bytes.min(MAX_CONTENT_BYTES);
    let effective = Limits {
        max_file_bytes: max,
        ..limits
    };
    let id = resolve_space(call, space).await?;
    let path = args.path;
    call.read(id, move |connection| async move {
        let request = connection.timeouts().request;
        let entry = connection
            .request_file(request, || connection.client().stat(&path))
            .await?;
        match pb::FileType::try_from(entry.r#type) {
            Ok(pb::FileType::Directory) => return Err(errors::is_folder()),
            Ok(pb::FileType::File) | Ok(pb::FileType::Unspecified) => {}
            _ => return Err(errors::desktop_failed()),
        }
        check_file_size(entry.size, &effective)?;
        let bytes = transfer::download(&connection, &path, effective).await?;
        let size = bytes.len() as u64;
        let (content, encoding) = match String::from_utf8(bytes) {
            Ok(text) => (text, "utf8"),
            Err(error) => (
                base64::engine::general_purpose::STANDARD.encode(error.into_bytes()),
                "base64",
            ),
        };
        Ok(json!({
            "content": content,
            "encoding": encoding,
            "size": size,
        }))
    })
    .await
}
