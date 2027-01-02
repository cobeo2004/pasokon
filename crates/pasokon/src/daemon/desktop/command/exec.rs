//! Running a shell command on the desktop and collecting its bounded output.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::Command;
use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::runner::{self, Capture, Limits, Request};
use super::status;
use super::stop;
use crate::daemon::desktop::call::{Call, Turn};
use crate::daemon::desktop::connection::Connection;
use crate::daemon::desktop::errors;
use crate::daemon::desktop::files::{MAX_PATH_BYTES, validate_guest_path};
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_COMMAND_CHARS: usize = 32_768;
const DEFAULT_CWD: &str = "/home/cua";
const DEFAULT_TIMEOUT_S: u32 = 60;
const MIN_TIMEOUT_S: u32 = 1;
const MAX_TIMEOUT_S: u32 = 600;
const EXTRA_SECONDS: u64 = 5;
const KEEP_BYTES: usize = 32 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExecArgs {
    /// The shell command to run, 1 to 32768 characters
    #[schemars(length(min = 1, max = MAX_COMMAND_CHARS))]
    command: String,
    /// The absolute desktop folder to run in, default /home/cua
    #[serde(default)]
    #[schemars(length(max = MAX_PATH_BYTES))]
    cwd: Option<String>,
    /// How many seconds the command may run, 1 to 600, default 60
    #[serde(default)]
    #[schemars(range(min = MIN_TIMEOUT_S, max = MAX_TIMEOUT_S))]
    timeout_seconds: Option<u32>,
}

pub(crate) async fn exec(call: &Call, space: &SpaceSpec, raw: Value) -> Result<Value, CoreError> {
    let args: ExecArgs = parse_args(raw)?;
    let length = args.command.chars().count();
    if length == 0 || length > MAX_COMMAND_CHARS {
        return Err(errors::invalid_input());
    }
    let timeout_seconds = args.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_S);
    if !(MIN_TIMEOUT_S..=MAX_TIMEOUT_S).contains(&timeout_seconds) {
        return Err(errors::invalid_input());
    }
    if let Some(cwd) = &args.cwd {
        validate_guest_path(cwd)?;
    }
    let id = resolve_space(call, space).await?;
    let shared = stop::handle();
    let release_shared = Arc::clone(&shared);
    let release = async move {
        stop::stop(&release_shared).await;
    };
    let caller_gone = call.caller_gone.clone();
    call.change_with_release(
        id,
        Turn::Skip,
        move |connection| async move {
            run(
                connection,
                args.command,
                args.cwd,
                timeout_seconds,
                shared,
                caller_gone,
            )
            .await
        },
        release,
    )
    .await
}

async fn run(
    connection: Connection,
    command: String,
    cwd: Option<String>,
    timeout_seconds: u32,
    shared: stop::Handle,
    caller_gone: CancellationToken,
) -> Result<Value, CoreError> {
    if let Some(dir) = &cwd {
        let request = connection.timeouts().request;
        let client = connection.client().clone();
        let path = dir.clone();
        let entry = connection
            .request_file(request, || async move { client.stat(&path).await })
            .await?;
        if caller_gone.is_cancelled() {
            return Err(errors::caller_gone_error());
        }
        if matches!(
            pb_file_type(&entry),
            Ok(cua_spacesd_client::pb::FileType::File)
        ) {
            return Err(errors::not_folder());
        }
    }
    let cwd = cwd.unwrap_or_else(|| DEFAULT_CWD.to_string());
    let cmd = Command::shell(command).cwd(cwd);
    let request = Request {
        command: cmd,
        limits: Limits {
            timeout: Duration::from_secs(u64::from(timeout_seconds)),
            grace: Duration::from_secs(EXTRA_SECONDS),
        },
        capture: Capture {
            stdout: KEEP_BYTES,
            stderr: KEEP_BYTES,
        },
        stdin: None,
        kill_on_disconnect: true,
    };
    let output = runner::run(request, connection, shared, caller_gone).await?;
    let (stdout, stdout_cut) = output.stdout.finish();
    let (stderr, stderr_cut) = output.stderr.finish();
    Ok(json!({
        "exitCode": output.status.code,
        "signal": status::signal_name(&output.status),
        "timedOut": output.status.timed_out,
        "stdout": stdout,
        "stderr": stderr,
        "truncated": stdout_cut || stderr_cut || output.dropped > 0,
        "droppedBytes": output.dropped,
    }))
}

fn pb_file_type(
    entry: &cua_spacesd_client::pb::EntryInfo,
) -> Result<cua_spacesd_client::pb::FileType, ()> {
    cua_spacesd_client::pb::FileType::try_from(entry.r#type).map_err(|_| ())
}
