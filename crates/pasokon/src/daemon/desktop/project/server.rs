//! The project's dev server process on the desktop, found by one fixed tag.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::{Command, Error as ClientError, ProcessEvent, ProcessRef, Replay, pb};
use pasokon_core::CoreError;
use tokio_util::sync::CancellationToken;

use super::busy;
use super::errors;
use super::sweep;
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
    pub(crate) pid: u32,
    pub(crate) state: State,
    pub(crate) output_end_offset: u64,
    pub(crate) scrollback_start_offset: u64,
}

/// Starts the dev server under its fixed tag and leaves it running.
///
/// The start holds the busy place until the computer has answered: a start nobody wants any more
/// is killed by the tag, which must not belong to a later job's server by then.
pub(crate) async fn start(
    connection: &Connection,
    shared: StopHandle,
    busy: Arc<busy::Guard>,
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
    let started = command_start::run(command, connection.clone(), tag, Arc::clone(&shared));
    let mut task = tokio::spawn(async move {
        let _busy = busy;
        started.await
    });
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
    let client = connection.client().clone();
    let list = connection
        .request(limit, || async move { client.list_processes(true).await })
        .await?;
    for info in list {
        if info.tag != TAG {
            continue;
        }
        let running =
            pb::ProcessState::try_from(info.state).ok() == Some(pb::ProcessState::Running);
        let exit_code = if running {
            None
        } else {
            info.end.as_ref().and_then(|end| end.exit_code)
        };
        return Ok(Some(Found {
            pid: info.pid,
            state: State { running, exit_code },
            output_end_offset: info.output_end_offset,
            scrollback_start_offset: info.scrollback_start_offset,
        }));
    }
    Ok(None)
}

/// Stops the tagged server and what its shell left behind, answering whether any of it was running.
pub(crate) async fn stop(connection: &Connection) -> Result<bool, CoreError> {
    let Some(found) = find_info(connection).await? else {
        return Ok(false);
    };
    let began = tokio::time::Instant::now();
    let term_wait = timing::current().stop_term_wait;
    if found.state.running {
        signal(connection, pb::Signal::Term).await?;
        if !wait_stopped(connection, term_wait).await? {
            signal(connection, pb::Signal::Kill).await?;
            if !wait_stopped(connection, timing::current().stop_kill_wait).await? {
                return Err(errors::desktop_failed());
            }
        }
    }
    let rest = term_wait.saturating_sub(began.elapsed());
    let left = sweep::run(connection, found.pid, found.state.running, rest).await?;
    Ok(found.state.running || left)
}

async fn signal(connection: &Connection, signal: pb::Signal) -> Result<(), CoreError> {
    let client = connection.client().clone();
    let limit = connection.timeouts().request;
    let selector = ProcessRef::Tag(TAG.to_string());
    let sent = connection
        .request_client(limit, || async move {
            client.signal_group(selector, signal).await
        })
        .await;
    match sent {
        // It ended by itself after we last asked.
        Ok(()) | Err(ClientError::ProcessNotFound(_)) => Ok(()),
        Err(error) => Err(connection.fail(error)),
    }
}

async fn wait_stopped(connection: &Connection, wait: Duration) -> Result<bool, CoreError> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        match find_info(connection).await? {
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
    let target = found.output_end_offset;
    let from = target
        .saturating_sub(REPLAY_BYTES)
        .max(found.scrollback_start_offset);
    let client = connection.client().clone();
    let limit = connection.timeouts().request;
    let selector = ProcessRef::Tag(TAG.to_string());
    let attached = connection
        .request(limit, || async move {
            client.attach(selector, Replay::FromOffset(from)).await
        })
        .await;
    let Ok(mut handle) = attached else {
        return (String::new(), target > 0);
    };
    let mut captured = Captured::new(REPLAY_BYTES as usize);
    let deadline = tokio::time::Instant::now() + timing::current().attach_timeout;
    loop {
        let offset = handle.output_offset();
        if offset >= target {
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
            }
            Ok(Ok(Some(ProcessEvent::Exit(_)))) => break,
            _ => break,
        }
    }
    handle.detach();
    let whole = captured.total() >= target.saturating_sub(from);
    let (text, cut) = captured.finish();
    let truncated = cut || from > 0 || !whole;
    (text, truncated)
}
