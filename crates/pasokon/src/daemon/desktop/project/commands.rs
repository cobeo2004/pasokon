//! Running a project's setup commands in order.

use std::time::Duration;

use cua_spacesd_client::Command;
use pasokon_core::CoreError;

use super::answer;
use super::job::Job;
use super::outcome::CommandCause;
use super::timing;
use crate::daemon::desktop::command::runner::{self, Capture, Limits, Request};
use crate::daemon::desktop::command::signal_name;

const KEEP_BYTES: usize = 16 * 1024;

/// One setup command that did not end with exit code zero.
pub(crate) struct CommandFailure {
    pub(crate) index: usize,
    pub(crate) total: usize,
    pub(crate) cause: CommandCause,
    pub(crate) output: String,
    pub(crate) truncated: bool,
}

impl std::fmt::Debug for CommandFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandFailure")
            .field("index", &self.index)
            .field("total", &self.total)
            .field("output", &"[private]")
            .field("truncated", &self.truncated)
            .finish()
    }
}

impl Job {
    pub(crate) async fn run_commands(
        &self,
        commands: &[String],
        out: &mut Vec<serde_json::Value>,
    ) -> Result<Option<CommandFailure>, CoreError> {
        let timing = timing::current();
        let total = commands.len();
        let total_deadline = tokio::time::Instant::now() + timing.command_all;
        for (index, line) in commands.iter().enumerate() {
            self.check_caller()?;
            let remaining = total_deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                out.push(answer::command_json(index, None, None, true, 0.0));
                return Ok(Some(CommandFailure {
                    index,
                    total,
                    cause: CommandCause::Timeout,
                    output: String::new(),
                    truncated: false,
                }));
            }
            let timeout = timing.command_each.min(remaining);
            let started = tokio::time::Instant::now();
            let request = Request {
                command: Command::shell(line).cwd("/workspace"),
                limits: Limits {
                    timeout,
                    grace: Duration::ZERO,
                },
                capture: Capture {
                    stdout: KEEP_BYTES,
                    stderr: KEEP_BYTES,
                },
                stdin: None,
                kill_on_disconnect: true,
            };
            let output = runner::run(
                request,
                self.connection.clone(),
                self.step.clone(),
                self.caller_gone.clone(),
            )
            .await?;
            let elapsed = started.elapsed();
            let (code, signal, timed_out, signal_number) = {
                let status = &output.status;
                (
                    status.code,
                    signal_name(status).map(str::to_string),
                    status.timed_out,
                    status.signal_number,
                )
            };
            let cause = if timed_out {
                Some(CommandCause::Timeout)
            } else if signal.is_some() || signal_number.is_some() {
                Some(CommandCause::Signal)
            } else {
                match code {
                    Some(0) => None,
                    Some(value) => Some(CommandCause::Exit(value)),
                    None => Some(CommandCause::Signal),
                }
            };
            out.push(answer::command_json(
                index,
                code,
                signal.as_deref(),
                timed_out,
                elapsed.as_secs_f64(),
            ));
            if let Some(cause) = cause {
                let (stdout, stdout_cut) = output.stdout.finish();
                let (stderr, stderr_cut) = output.stderr.finish();
                let truncated = stdout_cut || stderr_cut || output.dropped > 0;
                return Ok(Some(CommandFailure {
                    index,
                    total,
                    cause,
                    output: format!("{stdout}{stderr}"),
                    truncated,
                }));
            }
        }
        Ok(None)
    }
}
