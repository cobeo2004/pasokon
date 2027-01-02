//! The project's dev server process on the desktop, found by one fixed tag.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::{Command, ProcessEvent, ProcessRef, Replay, pb};
use pasokon_core::CoreError;
use tokio_util::sync::CancellationToken;

use super::errors;
use super::timing;
use crate::daemon::desktop::command::output::Captured;
use crate::daemon::desktop::command::start as command_start;
use crate::daemon::desktop::command::{StopHandle, stop_process};
use crate::daemon::desktop::connection::Connection;

/// The one tag under which a project's server runs.
pub(crate) const TAG: &str = "pasokon-dev-server";
const SCROLLBACK_BYTES: u64 = 262_144;
const REPLAY_BYTES: u64 = 16_384;

/// Whether the tagged server runs, and how it ended if it does not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct State {
    pub(crate) running: bool,
    pub(crate) exit_code: Option<i32>,
}

/// A server found by the tag, with the output offsets of that moment.
#[derive(Clone, Copy)]
pub(crate) struct Found {
    pub(crate) state: State,
    pub(crate) output_end_offset: u64,
    pub(crate) scrollback_start_offset: u64,
}

/// Starts the dev server under its fixed tag and leaves it running.
pub(crate) async fn start(
    connection: &Connection,
    shared: StopHandle,
    caller_gone: &CancellationToken,
    line: &str,
) -> Result<(), CoreError> {
    let mut command = Command::shell(line)
        .cwd("/workspace")
        .tag(TAG)
        .scrollback(SCROLLBACK_BYTES)
        .stdin(false);
    command.kill_on_disconnect = false;
    let tag = TAG.to_string();
    let start_shared = Arc::clone(&shared);
    let mut task = tokio::spawn(command_start::run(
        command,
        connection.clone(),
        tag,
        start_shared,
    ));
    let outcome = tokio::select! {
        biased;
        _ = caller_gone.cancelled() => {
            stop_process(&shared).await;
            return Err(errors::caller_gone_error());
        }
        joined = &mut task => match joined {
            Ok(outcome) => outcome,
            Err(_) => return Err(errors::desktop_failed()),
        },
    };
    match outcome {
        command_start::StartOutcome::Started(handle) => {
            let handle = *handle;
            handle.detach();
            Ok(())
        }
        command_start::StartOutcome::Unwanted => Err(errors::caller_gone_error()),
        command_start::StartOutcome::Failed(error) => Err(error),
    }
}

/// Reads the tagged server's state, if any process has that tag.
pub(crate) async fn find(connection: &Connection) -> Result<Option<State>, CoreError> {
    Ok(find_info(connection).await?.map(|found| found.state))
}

/// Reads the tagged server's state and output offsets.
pub(crate) async fn find_info(connection: &Connection) -> Result<Option<Found>, CoreError> {
    let limit = connection.timeouts().request;
    find_with(connection, limit).await
}

async fn find_with(
    connection: &Connection,
    limit: Duration,
) -> Result<Option<Found>, CoreError> {
    let client = connection.client().clone();
    let list = connection
        .request(limit, || async move { client.list_processes(true).await })
        .await?;
    for info in list {
        if info.tag != TAG {
            continue;
        }
        let running = pb::ProcessState::try_from(info.state).ok()
            == Some(pb::ProcessState::Running);
        let exit_code = if running {
            None
        } else {
            info.end.as_ref().and_then(|end| end.exit_code)
        };
        return Ok(Some(Found {
            state: State { running, exit_code },
            output_end_offset: info.output_end_offset,
            scrollback_start_offset: info.scrollback_start_offset,
        }));
    }
    Ok(None)
}

/// Stops the tagged server, answering whether one was running.
pub(crate) async fn stop(connection: &Connection) -> Result<bool, CoreError> {
    let Some(found) = find_info(connection).await? else {
        return Ok(false);
    };
    if !found.state.running {
        return Ok(false);
    }
    signal(connection, pb::Signal::Term).await?;
    if wait_stopped(connection, timing::current().stop_term_wait).await? {
        return Ok(true);
    }
    signal(connection, pb::Signal::Kill).await?;
    if wait_stopped(connection, timing::current().stop_kill_wait).await? {
        return Ok(true);
    }
    Err(errors::desktop_failed())
}

async fn signal(connection: &Connection, signal: pb::Signal) -> Result<(), CoreError> {
    let client = connection.client().clone();
    let limit = connection.timeouts().request;
    let selector = ProcessRef::Tag(TAG.to_string());
    connection
        .request(limit, || async move {
            client.signal_group(selector, signal).await
        })
        .await?;
    Ok(())
}

async fn wait_stopped(connection: &Connection, wait: Duration) -> Result<bool, CoreError> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Ok(false);
        }
        let limit = connection.timeouts().request.min(remaining);
        match find_with(connection, limit).await? {
            Some(found) if found.state.running => {}
            _ => return Ok(true),
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Ok(false);
        }
        tokio::time::sleep(remaining.min(timing::current().stop_poll)).await;
    }
}

/// Reads the end of the server's output without ever signalling it.
pub(crate) async fn output(connection: &Connection, found: &Found) -> (String, bool) {
    let client = connection.client().clone();
    let limit = connection.timeouts().request;
    let selector = ProcessRef::Tag(TAG.to_string());
    let attached = connection
        .request(limit, || async move {
            client.attach(selector, Replay::LastBytes(REPLAY_BYTES)).await
        })
        .await;
    let Ok(mut handle) = attached else {
        return (String::new(), false);
    };
    let mut captured = Captured::new(REPLAY_BYTES as usize);
    let target = found.output_end_offset;
    let deadline = tokio::time::Instant::now() + timing::current().attach_timeout;
    let mut read_any = false;
    loop {
        let offset = handle.output_offset();
        if offset >= target && (target == 0 || offset <= target || read_any) {
            break;
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        let next = tokio::time::timeout(remaining, handle.next_event()).await;
        match next {
            Ok(Ok(Some(ProcessEvent::Stdout { data, .. })))
            | Ok(Ok(Some(ProcessEvent::Stderr { data, .. })))
            | Ok(Ok(Some(ProcessEvent::Pty { data, .. }))) => {
                captured.push(&data);
                read_any = true;
            }
            Ok(Ok(Some(ProcessEvent::Exit(_)))) => break,
            _ => break,
        }
    }
    handle.detach();
    let (text, cut) = captured.finish();
    let truncated =
        cut || found.output_end_offset > REPLAY_BYTES || found.scrollback_start_offset > 0;
    (text, truncated)
}
