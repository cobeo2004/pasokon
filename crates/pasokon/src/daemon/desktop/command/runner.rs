//! Starting a desktop command and collecting its bounded streams.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::{Command, ExitStatus, ProcessEvent, ProcessHandle};
use pasokon_core::CoreError;
use tokio_util::sync::CancellationToken;

use super::output::Captured;
use super::start::{self, StartOutcome};
use super::status;
use super::stop;
use crate::daemon::desktop::connection::Connection;
use crate::daemon::desktop::errors;

/// Client and desktop limits for one command.
pub(crate) struct Limits {
    pub(crate) timeout: Duration,
    pub(crate) grace: Duration,
}

/// Bytes kept from each stream edge.
pub(crate) struct Capture {
    pub(crate) stdout: usize,
    pub(crate) stderr: usize,
}

/// One command to run, with its limits, capture sizes and optional stdin.
pub(crate) struct Request {
    pub(crate) command: Command,
    pub(crate) limits: Limits,
    pub(crate) capture: Capture,
    pub(crate) stdin: Option<Vec<u8>>,
    pub(crate) kill_on_disconnect: bool,
}

/// A finished command's capture, exit status and dropped output bytes.
pub(crate) struct Output {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: Captured,
    pub(crate) stderr: Captured,
    pub(crate) dropped: u64,
}

pub(crate) async fn run(
    request: Request,
    connection: Connection,
    shared: stop::Handle,
    caller_gone: CancellationToken,
) -> Result<Output, CoreError> {
    let output = run_raw(request, connection, shared, caller_gone).await?;
    status::check(&output.status)?;
    Ok(output)
}

/// Runs a command and returns its status even when it failed to start.
pub(crate) async fn run_raw(
    request: Request,
    connection: Connection,
    shared: stop::Handle,
    caller_gone: CancellationToken,
) -> Result<Output, CoreError> {
    let mut cmd = request.command;
    let tag = stop::new_tag();
    cmd = cmd.tag(tag.clone()).timeout(request.limits.timeout);
    cmd.kill_on_disconnect = request.kill_on_disconnect;
    if request.stdin.is_some() {
        cmd.stdin = true;
    }
    let start_connection = connection.clone();
    let start_shared = Arc::clone(&shared);
    let mut start_task = tokio::spawn(start::run(cmd, start_connection, tag, start_shared));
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
    let lost_before_start = handle.output_offset();
    let deadline = tokio::time::Instant::now() + request.limits.timeout + request.limits.grace;
    if let Some(input) = request.stdin {
        write_stdin(&handle, input, &connection, &shared, &caller_gone).await?;
        close_stdin(&handle, &connection, &shared, &caller_gone).await?;
    }
    let mut stdout = Captured::new(request.capture.stdout);
    let mut stderr = Captured::new(request.capture.stderr);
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
    Ok(Output {
        status,
        stdout,
        stderr,
        dropped,
    })
}

async fn write_stdin(
    handle: &ProcessHandle,
    input: Vec<u8>,
    connection: &Connection,
    shared: &stop::Handle,
    caller_gone: &CancellationToken,
) -> Result<(), CoreError> {
    let limit = connection.timeouts().request;
    let writing = tokio::time::timeout(limit, handle.write_stdin(input));
    tokio::pin!(writing);
    tokio::select! {
        biased;
        _ = caller_gone.cancelled() => {
            stop::stop(shared).await;
            Err(errors::caller_gone_error())
        }
        result = &mut writing => match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => {
                if errors::drops_connection(&error) {
                    stop::stop(shared).await;
                    Err(connection.fail(error))
                } else {
                    Ok(())
                }
            }
            Err(_) => {
                stop::stop(shared).await;
                Err(connection.timed_out())
            }
        },
    }
}

async fn close_stdin(
    handle: &ProcessHandle,
    connection: &Connection,
    shared: &stop::Handle,
    caller_gone: &CancellationToken,
) -> Result<(), CoreError> {
    let limit = connection.timeouts().request;
    let closing = tokio::time::timeout(limit, handle.close_stdin());
    tokio::pin!(closing);
    tokio::select! {
        biased;
        _ = caller_gone.cancelled() => {
            stop::stop(shared).await;
            Err(errors::caller_gone_error())
        }
        result = &mut closing => match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => {
                if errors::drops_connection(&error) {
                    stop::stop(shared).await;
                    Err(connection.fail(error))
                } else {
                    Ok(())
                }
            }
            Err(_) => {
                stop::stop(shared).await;
                Err(connection.timed_out())
            }
        },
    }
}
