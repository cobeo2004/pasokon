//! Arguments, run, progress and answer of the code-mode `execute` tool.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rmcp::model::{CallToolResult, ProgressNotificationParam};
use rmcp::service::{RequestContext, RoleServer};
use serde::Deserialize;
use serde_json::Value;

use super::answer;
use super::server::{self, Server};
use super::spawn;
use super::wire::ScriptLine;
use crate::codemode::Report;
use crate::codemode::limits::{
    DEFAULT_TIMEOUT_SECONDS, MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS, SCRIPT_BYTES,
};

/// The fixed error message for wrong `execute` arguments.
pub const ARGUMENTS_MESSAGE: &str = "The arguments are script and timeoutSeconds.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExecuteArgs {
    script: String,
    #[serde(default)]
    timeout_seconds: Option<u32>,
}

/// Runs one `execute` call.
pub async fn call(
    server: &Server,
    arguments: Value,
    context: RequestContext<RoleServer>,
) -> CallToolResult {
    let args: ExecuteArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(_) => return arguments_error(),
    };
    let timeout = match args.timeout_seconds {
        Some(seconds) => seconds,
        None => DEFAULT_TIMEOUT_SECONDS as u32,
    };
    if timeout < MIN_TIMEOUT_SECONDS as u32
        || timeout > MAX_TIMEOUT_SECONDS as u32
        || args.script.is_empty()
        || args.script.len() > SCRIPT_BYTES
    {
        return arguments_error();
    }
    let (cancel, cancel_watcher) = server::cancel_on(&context.ct, &server.shutdown);
    let permit = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            cancel_watcher.abort();
            return cancelled_report();
        }
        acquired = server.runs.clone().acquire_owned() => match acquired {
            Ok(permit) => permit,
            Err(_) => {
                cancel_watcher.abort();
                return answer::report(&Report::fixed(
                    "backend_failed",
                    "The script could not be run.",
                ));
            }
        },
    };
    if cancel.is_cancelled() {
        drop(permit);
        cancel_watcher.abort();
        return cancelled_report();
    }
    let waiting = Arc::new(AtomicBool::new(false));
    let start = Instant::now();
    let progress = match context.meta.get_progress_token() {
        Some(token) => {
            let interval = progress_interval(server);
            let progress_cancel = cancel.clone();
            let progress_waiting = Arc::clone(&waiting);
            let peer = context.peer.clone();
            Some(tokio::spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        _ = progress_cancel.cancelled() => return,
                        _ = tokio::time::sleep(interval) => {}
                    }
                    let message = if progress_waiting.load(Ordering::SeqCst) {
                        "Waiting for a person."
                    } else {
                        "Running."
                    };
                    let params = ProgressNotificationParam::new(
                        token.clone(),
                        start.elapsed().as_secs_f64(),
                    )
                    .with_message(message);
                    let _ = peer.notify_progress(params).await;
                }
            }))
        }
        None => None,
    };
    let line = ScriptLine {
        agent: server.client.agent().clone(),
        space: server.client.space().clone(),
        script: args.script,
        timeout_seconds: u64::from(timeout),
    };
    let outcome = spawn::run(&server.program, &line, cancel.clone(), Arc::clone(&waiting)).await;
    if let Some(task) = progress {
        task.abort();
    }
    cancel_watcher.abort();
    drop(permit);
    match outcome {
        spawn::Outcome::Final(line) => answer::final_line(&line),
        spawn::Outcome::Cancelled => cancelled_report(),
        spawn::Outcome::Failed => answer::report(&Report::fixed(
            "backend_failed",
            "The script could not be run.",
        )),
    }
}

fn arguments_error() -> CallToolResult {
    answer::report(&Report::fixed("invalid_input", ARGUMENTS_MESSAGE))
}

fn cancelled_report() -> CallToolResult {
    answer::report(&Report::fixed("cancelled", "The script was cancelled."))
}

fn progress_interval(server: &Server) -> Duration {
    if server.progress_interval.is_zero() {
        Duration::from_millis(1)
    } else {
        server.progress_interval
    }
}
