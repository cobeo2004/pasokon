//! Writing a file on the desktop.

use base64::Engine as _;
use pasokon_core::{CoreError, Limits, check_file_size};
use schemars::JsonSchema;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use super::super::call::{Call, Turn};
use super::super::errors;
use super::guest_path;
use super::transfer;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_CONTENT_BYTES: u64 = 1024 * 1024;

#[derive(JsonSchema)]
#[schemars(rename_all = "lowercase", inline)]
pub(crate) enum Encoding {
    Utf8,
    Base64,
}

impl<'de> Deserialize<'de> for Encoding {
    /// Reads only a plain string: a derived enum also accepts an object such as {"utf8": null}.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match String::deserialize(deserializer)?.as_str() {
            "utf8" => Ok(Self::Utf8),
            "base64" => Ok(Self::Base64),
            _ => Err(D::Error::custom("unknown name")),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteArgs {
    /// The absolute path on the desktop, at most 4096 bytes
    #[schemars(length(max = guest_path::MAX_PATH_BYTES))]
    path: String,
    /// The content to write, at most the file size limit
    content: String,
    /// The content encoding: utf8 or base64, default utf8
    #[serde(default)]
    encoding: Option<Encoding>,
}

pub(crate) async fn fs_write(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: WriteArgs = parse_args(raw)?;
    guest_path::validate(&args.path)?;
    let bytes = match args.encoding.unwrap_or(Encoding::Utf8) {
        Encoding::Utf8 => args.content.into_bytes(),
        Encoding::Base64 => base64::engine::general_purpose::STANDARD
            .decode(args.content.as_bytes())
            .map_err(|_| errors::invalid_input())?,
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
        let size = transfer::upload(&connection, &path, bytes).await?;
        Ok(json!({"size": size}))
    })
    .await
}
