//! JSON answers shared by setup, start and status.

use serde_json::{Value, json};

use super::server;

pub(crate) fn server_json(state: server::State, url: Option<String>) -> Value {
    json!({
        "state": if state.running { "running" } else { "exited" },
        "url": url,
        "exitCode": state.exit_code,
    })
}

pub(crate) fn command_json(
    index: usize,
    exit_code: Option<i32>,
    signal: Option<&str>,
    timed_out: bool,
    seconds: f64,
) -> Value {
    json!({
        "index": index,
        "exitCode": exit_code,
        "signal": signal,
        "timedOut": timed_out,
        "seconds": seconds,
    })
}

pub(crate) fn ok(
    sync: Option<Value>,
    commands: Vec<Value>,
    server: Option<Value>,
    missing: Vec<String>,
) -> Value {
    json!({
        "ok": true,
        "failed": Value::Null,
        "sync": sync,
        "commands": commands,
        "server": server,
        "output": Value::Null,
        "truncated": false,
        "missingCredentials": missing,
    })
}

pub(crate) fn failed(
    failed: &str,
    sync: Option<Value>,
    commands: Vec<Value>,
    server: Option<Value>,
    output: String,
    truncated: bool,
    missing: Vec<String>,
) -> Value {
    json!({
        "ok": false,
        "failed": failed,
        "sync": sync,
        "commands": commands,
        "server": server,
        "output": output,
        "truncated": truncated,
        "missingCredentials": missing,
    })
}
