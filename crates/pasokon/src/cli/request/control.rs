//! Tool arguments for exec and the takeover commands.

use std::time::Duration;

use serde_json::json;

use super::super::args::{ExecArgs, RequestHumanTakeoverArgs, TakeoverStatusArgs};
use super::prepare::{
    Action, PrepareError, Prepared, object, read_text, simple, with, with_action,
};
use crate::client::limit;

/// The client time limit for an `exec` call: its own time plus 120 seconds.
pub fn exec_limit(timeout_seconds: Option<u32>) -> Duration {
    limit::exec_limit(timeout_seconds)
}

pub(super) fn exec_args(args: &ExecArgs) -> Result<Prepared, PrepareError> {
    let command = read_text(&args.command)?;
    let mut entries = vec![("command", json!(command))];
    with(&mut entries, "cwd", args.cwd.as_ref().map(|v| json!(v)));
    with(
        &mut entries,
        "timeoutSeconds",
        args.timeout_seconds.map(|v| json!(v)),
    );
    let args = object(entries);
    let limit = limit::tool_limit("exec", &args);
    let prepared = simple("exec", args, limit);
    Ok(with_action(prepared, Action::Exec))
}

pub(super) fn request_args(
    args: &RequestHumanTakeoverArgs,
    limit: Duration,
) -> Result<Prepared, PrepareError> {
    let reason = read_text(&args.reason)?;
    let mut entries = vec![("reason", json!(reason))];
    with(
        &mut entries,
        "timeoutSeconds",
        args.timeout_seconds.map(|v| json!(v)),
    );
    let prepared = simple("request_human_takeover", object(entries), limit);
    Ok(with_action(
        prepared,
        Action::RequestHumanTakeover { once: args.once },
    ))
}

pub(super) fn status_args(
    args: &TakeoverStatusArgs,
    limit: Duration,
) -> Result<Prepared, PrepareError> {
    let mut entries = Vec::new();
    with(
        &mut entries,
        "waitSeconds",
        args.wait_seconds.map(|v| json!(v)),
    );
    let prepared = simple("takeover_status", object(entries), limit);
    Ok(with_action(prepared, Action::TakeoverStatus))
}
