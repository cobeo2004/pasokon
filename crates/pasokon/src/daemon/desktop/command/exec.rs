//! Running a shell command on the desktop and collecting its bounded output.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::{Command, ExitStatus, ProcessEvent};
use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::output::Captured;
use super::start::{self, StartOutcome};
use super::status;
use super::stop;
use crate::daemon::desktop::call::{Call, Turn};
use crate::daemon::desktop::connection::Connection;
use crate::daemon::desktop::errors;
use crate::daemon::desktop::files::validate_guest_path;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_COMMAND_CHARS: usize = 32_768;
const DEFAULT_CWD: &str = "/home/cua";
const DEFAULT_TIMEOUT_S: u32 = 60;
const EXTRA_SECONDS: u64 = 5;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExecArgs {
    command: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    timeout_seconds: Option<u32>,
}

pub(crate) async fn exec(call: &Call, space: &SpaceSpec, raw: Value) -> Result<Value, CoreError> {
    let args: ExecArgs = parse_args(raw)?;
    let length = args.command.chars().count();
    if length == 0 || length > MAX_COMMAND_CHARS {
        return Err(errors::invalid_input());
    }
    let timeout_seconds = args.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_S);
    if !(1..=600).contains(&timeout_seconds) {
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
    let tag = stop::new_tag();
    let mut cmd = Command::shell(command)
        .cwd(cwd)
        .timeout(Duration::from_secs(u64::from(timeout_seconds)))
        .tag(tag.clone());
    cmd.kill_on_disconnect = true;
    let start_connection = connection.clone();
    let start_shared = Arc::clone(&shared);
    let start_tag = tag.clone();
    let mut start_task = tokio::spawn(start::run(cmd, start_connection, start_tag, start_shared));
    let outcome = tokio::select! {
        biased;
        _ = caller_gone.cancelled() => {
            stop::stop(&shared).await;
            return Err(errors::caller_gone_error());
        }
        outcome = &mut start_task => match outcome {
            Ok(outcome) => outcome,
            Err(_) => return Err(errors::desktop_failed()),
        },
    };
    let mut handle = match outcome {
        StartOutcome::Started(handle) => *handle,
        StartOutcome::Unwanted => return Err(errors::caller_gone_error()),
        StartOutcome::Failed(error) => return Err(error),
    };
    let deadline = tokio::time::Instant::now()
        + Duration::from_secs(u64::from(timeout_seconds))
        + Duration::from_secs(EXTRA_SECONDS);
    let lost_before_start = handle.output_offset();
    let mut stdout = Captured::new();
    let mut stderr = Captured::new();
    let status = loop {
        let next = tokio::select! {
            biased;
            _ = caller_gone.cancelled() => {
                stop::stop(&shared).await;
                return Err(errors::caller_gone_error());
            }
            next = tokio::time::timeout_at(deadline, handle.next_event()) => next,
        };
        match next {
            Ok(Ok(Some(ProcessEvent::Stdout { data, .. }))) => stdout.push(&data),
            Ok(Ok(Some(ProcessEvent::Stderr { data, .. }))) => stderr.push(&data),
            Ok(Ok(Some(ProcessEvent::Pty { data, .. }))) => stdout.push(&data),
            Ok(Ok(Some(ProcessEvent::Exit(exit)))) => break exit,
            Ok(Ok(None)) => {
                // ProcessHandle yields None only after Exit was already returned;
                // this guard is not reachable by a test.
                stop::stop(&shared).await;
                return Err(errors::desktop_failed());
            }
            Ok(Err(error)) => {
                stop::stop(&shared).await;
                return Err(connection.fail(error));
            }
            Err(_) => {
                stop::stop(&shared).await;
                break ExitStatus {
                    timed_out: true,
                    ..Default::default()
                };
            }
        }
    };
    let dropped = lost_before_start.saturating_add(handle.dropped_bytes());
    status::check(&status)?;
    let (stdout, stdout_cut) = stdout.finish();
    let (stderr, stderr_cut) = stderr.finish();
    Ok(json!({
        "exitCode": status.code,
        "signal": status::signal_name(&status),
        "timedOut": status.timed_out,
        "stdout": stdout,
        "stderr": stderr,
        "truncated": stdout_cut || stderr_cut || dropped > 0,
        "droppedBytes": dropped,
    }))
}

fn pb_file_type(
    entry: &cua_spacesd_client::pb::EntryInfo,
) -> Result<cua_spacesd_client::pb::FileType, ()> {
    cua_spacesd_client::pb::FileType::try_from(entry.r#type).map_err(|_| ())
}
