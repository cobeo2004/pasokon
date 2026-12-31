//! Tool arguments for the desktop file commands.

use std::path::Path;
use std::time::Duration;

use serde_json::json;

use super::super::args::{CopyArgs, PathArgs, WriteArgs};
use super::super::input::{self, WriteContent};
use super::{Action, PrepareError, Prepared, object, simple};
use crate::client::ClientError;

pub(super) fn read_args(args: &PathArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let mut prepared = simple("fs_read", object(vec![("path", json!(args.path))]), limit);
    prepared.action = Action::FsRead;
    Ok(prepared)
}

pub(super) fn list_args(args: &PathArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    Ok(simple(
        "fs_list",
        object(vec![("path", json!(args.path))]),
        limit,
    ))
}

pub(super) fn write_args(args: &WriteArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let mut entries = vec![("path", json!(args.path))];
    match input::write_content(args.content.as_deref()).map_err(map_input)? {
        WriteContent::Text(text) => entries.push(("content", json!(text))),
        WriteContent::Binary(text) => {
            entries.push(("content", json!(text)));
            entries.push(("encoding", json!("base64")));
        }
    }
    Ok(simple("fs_write", object(entries), limit))
}

pub(super) fn copy_in_args(args: &CopyArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let from = absolute_path(&args.from)?;
    Ok(simple(
        "fs_copy_in",
        object(vec![("from", json!(from)), ("to", json!(args.to))]),
        limit,
    ))
}

pub(super) fn copy_out_args(args: &CopyArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let to = absolute_path(&args.to)?;
    Ok(simple(
        "fs_copy_out",
        object(vec![("from", json!(args.from)), ("to", json!(to))]),
        limit,
    ))
}

fn map_input(error: input::InputError) -> PrepareError {
    match error {
        input::InputError::Terminal => {
            PrepareError::Usage("content is needed on stdin, but stdin is a terminal".to_string())
        }
        input::InputError::Client(error) => PrepareError::Error(error),
    }
}

fn absolute_path(path: &str) -> Result<String, PrepareError> {
    let absolute = std::path::absolute(Path::new(path)).map_err(|_| bad_path())?;
    absolute
        .into_os_string()
        .into_string()
        .map_err(|_| bad_path())
}

fn bad_path() -> PrepareError {
    PrepareError::Error(ClientError::new("invalid_input", "The path is not valid."))
}
