//! Waiting for the project's server to answer its ready address.

use std::time::Duration;

use cua_spacesd_client::Command;
use pasokon_core::{CoreError, ReadyUrl};
use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::errors;
use super::server;
use super::timing;
use crate::daemon::desktop::command::runner::{self, Capture, Limits, Request, run_raw};
use crate::daemon::desktop::command::{StopHandle, stop_process};
use crate::daemon::desktop::connection::Connection;

const READY_PROGRAM: &str = include_str!("ready.py");
const MAX_ANSWER_BYTES: usize = 1_024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    ready: bool,
}

/// Runs the ready program in the computer while watching the server, answering whether it is ready.
pub(crate) async fn wait(
    connection: &Connection,
    url: &ReadyUrl,
    step: StopHandle,
    caller_gone: &CancellationToken,
) -> Result<bool, CoreError> {
    let timing = timing::current();
    let request = json!({
        "https": url.https,
        "host": url.host,
        "port": url.port,
        "path": url.path,
        "seconds": timing.ready_seconds_ms as f64 / 1000.0,
    });
    let stdin = serde_json::to_vec(&request).map_err(|_| errors::desktop_failed())?;
    let command = Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(READY_PROGRAM);
    let request = Request {
        command,
        limits: Limits {
            timeout: timing.ready_runner,
            grace: Duration::ZERO,
        },
        capture: Capture {
            stdout: MAX_ANSWER_BYTES,
            stderr: MAX_ANSWER_BYTES,
        },
        stdin: Some(stdin),
        kill_on_disconnect: true,
    };
    let future = run_raw(
        request,
        connection.clone(),
        step.clone(),
        caller_gone.clone(),
    );
    tokio::pin!(future);
    let mut next_watch = tokio::time::Instant::now();
    loop {
        tokio::select! {
            biased;
            _ = caller_gone.cancelled() => {
                stop_process(&step).await;
                return Err(errors::caller_gone_error());
            }
            outcome = &mut future => return parse_outcome(outcome),
            _ = tokio::time::sleep_until(next_watch) => {
                let found = match server::find(connection).await {
                    Ok(found) => found,
                    Err(error) => {
                        stop_process(&step).await;
                        return Err(error);
                    }
                };
                match found {
                    Some(state) if state.running => {
                        next_watch = tokio::time::Instant::now() + timing.watch_interval;
                    }
                    _ => {
                        stop_process(&step).await;
                        return Ok(false);
                    }
                }
            }
        }
    }
}

fn parse_outcome(outcome: Result<runner::Output, CoreError>) -> Result<bool, CoreError> {
    let output = outcome?;
    if output.status.timed_out {
        return Ok(false);
    }
    let status = &output.status;
    let clean = status.code == Some(0)
        && status.signal.is_none()
        && status.signal_number.is_none()
        && !status.timed_out
        && output.dropped == 0
        && output.stdout.total() <= MAX_ANSWER_BYTES as u64;
    if !clean {
        return Err(errors::desktop_failed());
    }
    let (text, cut) = output.stdout.finish();
    if cut {
        return Err(errors::desktop_failed());
    }
    let answer: Answer = serde_json::from_str(&text).map_err(|_| errors::desktop_failed())?;
    Ok(answer.ready)
}
