//! Running a shell command on the desktop and collecting its bounded output.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cua_spacesd_client::{
    Command, Error as ClientError, ExitStatus, ProcessEvent, ProcessHandle, ProcessRef,
    SpacesdClient, pb,
};
use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::output::Captured;
use crate::daemon::desktop::call::{Call, Turn};
use crate::daemon::desktop::connections::Connection;
use crate::daemon::desktop::errors;
use crate::daemon::desktop::files::validate_guest_path;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_COMMAND_CHARS: usize = 32_768;
const DEFAULT_CWD: &str = "/home/cua";
const DEFAULT_TIMEOUT_S: u32 = 60;
const EXTRA_SECONDS: u64 = 5;
const KILL_WAIT: Duration = Duration::from_millis(400);

static NEXT_TAG: AtomicU64 = AtomicU64::new(0);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExecArgs {
    command: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    timeout_seconds: Option<u32>,
}

struct KillTarget {
    client: SpacesdClient,
    pid: u32,
}

struct Shared {
    wanted: bool,
    target: Option<KillTarget>,
}

enum StartOutcome {
    Started(Box<ProcessHandle>),
    Unwanted,
    TimedOut,
    Failed(ClientError),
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
    let cwd = match args.cwd {
        Some(cwd) => cwd,
        None => DEFAULT_CWD.to_string(),
    };
    validate_guest_path(&cwd)?;
    let id = resolve_space(call, space).await?;
    let shared = Arc::new(Mutex::new(Shared {
        wanted: true,
        target: None,
    }));
    let release_shared = Arc::clone(&shared);
    let release = async move {
        let target = {
            let mut guard = match release_shared.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.wanted = false;
            guard.target.take()
        };
        if let Some(target) = target {
            let _ = target
                .client
                .signal_group(ProcessRef::Pid(target.pid), pb::Signal::Kill)
                .await;
        }
    };
    let caller_gone = call.caller_gone.clone();
    call.change_with_release(
        id,
        Turn::Skip,
        move |connection| async move {
            run(
                connection,
                args.command,
                cwd,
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
    cwd: String,
    timeout_seconds: u32,
    shared: Arc<Mutex<Shared>>,
    caller_gone: CancellationToken,
) -> Result<Value, CoreError> {
    let client = connection.client().clone();
    let tag = new_tag();
    let mut cmd = Command::shell(command)
        .cwd(cwd)
        .timeout(Duration::from_secs(u64::from(timeout_seconds)))
        .tag(tag.clone());
    cmd.kill_on_disconnect = true;
    let start_limit = connection.timeouts().request;
    let start_client = client.clone();
    let start_shared = Arc::clone(&shared);
    let mut start_task = tokio::spawn(async move {
        match tokio::time::timeout(start_limit, start_client.spawn(cmd)).await {
            Err(_) => {
                let _ = start_client
                    .signal_group(ProcessRef::Tag(tag), pb::Signal::Kill)
                    .await;
                StartOutcome::TimedOut
            }
            Ok(Err(error)) => StartOutcome::Failed(error),
            Ok(Ok(handle)) => {
                let wanted = {
                    let mut guard = match start_shared.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if guard.wanted {
                        guard.target = Some(KillTarget {
                            client: start_client.clone(),
                            pid: handle.pid(),
                        });
                    }
                    guard.wanted
                };
                if wanted {
                    StartOutcome::Started(Box::new(handle))
                } else {
                    let _ = handle.signal_group(pb::Signal::Kill).await;
                    StartOutcome::Unwanted
                }
            }
        }
    });
    let outcome = tokio::select! {
        biased;
        _ = caller_gone.cancelled() => {
            mark_unwanted(&shared);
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
        StartOutcome::TimedOut => return Err(errors::timeout_error()),
        StartOutcome::Failed(error) => return Err(connection.fail(error)),
    };
    let pid = handle.pid();
    let deadline = tokio::time::Instant::now()
        + Duration::from_secs(u64::from(timeout_seconds))
        + Duration::from_secs(EXTRA_SECONDS);
    let mut stdout = Captured::new();
    let mut stderr = Captured::new();
    let status = loop {
        let next = tokio::select! {
            biased;
            _ = caller_gone.cancelled() => {
                kill_group(&client, pid).await;
                return Err(errors::caller_gone_error());
            }
            next = tokio::time::timeout_at(deadline, handle.next_event()) => next,
        };
        match next {
            Ok(Ok(Some(ProcessEvent::Stdout { data, .. }))) => stdout.push(&data),
            Ok(Ok(Some(ProcessEvent::Stderr { data, .. }))) => stderr.push(&data),
            Ok(Ok(Some(ProcessEvent::Pty { data, .. }))) => stdout.push(&data),
            Ok(Ok(Some(ProcessEvent::Exit(exit)))) => break exit,
            Ok(Ok(None)) => break ExitStatus::default(),
            Ok(Err(error)) => {
                kill_group(&client, pid).await;
                return Err(connection.fail(error));
            }
            Err(_) => {
                kill_group(&client, pid).await;
                break ExitStatus {
                    timed_out: true,
                    ..Default::default()
                };
            }
        }
    };
    let (stdout, stdout_cut) = stdout.finish();
    let (stderr, stderr_cut) = stderr.finish();
    Ok(json!({
        "exitCode": status.code,
        "signal": signal_name(&status),
        "timedOut": status.timed_out,
        "stdout": stdout,
        "stderr": stderr,
        "truncated": stdout_cut || stderr_cut,
    }))
}

fn mark_unwanted(shared: &Arc<Mutex<Shared>>) {
    let mut guard = match shared.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.wanted = false;
}

async fn kill_group(client: &SpacesdClient, pid: u32) {
    let _ = tokio::time::timeout(
        KILL_WAIT,
        client.signal_group(ProcessRef::Pid(pid), pb::Signal::Kill),
    )
    .await;
}

fn signal_name(status: &ExitStatus) -> Option<&str> {
    if let Some(name) = status.signal_name.as_deref()
        && !name.is_empty()
    {
        return Some(name);
    }
    match status.signal {
        Some(pb::Signal::Hup) => Some("HUP"),
        Some(pb::Signal::Int) => Some("INT"),
        Some(pb::Signal::Quit) => Some("QUIT"),
        Some(pb::Signal::Kill) => Some("KILL"),
        Some(pb::Signal::Usr1) => Some("USR1"),
        Some(pb::Signal::Usr2) => Some("USR2"),
        Some(pb::Signal::Term) => Some("TERM"),
        Some(pb::Signal::Cont) => Some("CONT"),
        Some(pb::Signal::Stop) => Some("STOP"),
        Some(pb::Signal::Tstp) => Some("TSTP"),
        Some(pb::Signal::Winch) => Some("WINCH"),
        _ => None,
    }
}

fn new_tag() -> String {
    let random = getrandom::u64().unwrap_or_default();
    let count = NEXT_TAG.fetch_add(1, Ordering::Relaxed);
    format!("pasokon-exec-{random:016x}-{count:x}")
}
