//! Running the Python guest program and checking its answers.

use std::time::Duration;

use cua_spacesd_client::Command;
use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::errors;
use crate::daemon::desktop::command::StopHandle;
use crate::daemon::desktop::command::runner::{self, Capture, Limits, Request};
use crate::daemon::desktop::connection::Connection;

const PROGRAM: &str = include_str!("guest.py");
const STEP_TIMEOUT: Duration = Duration::from_secs(120);
const COMMIT_TIMEOUT: Duration = Duration::from_secs(60);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_ANSWER_BYTES: usize = 2 * 1024 * 1024;
const KEEP_STDERR_BYTES: usize = 8 * 1024;

/// What one commit wrote and removed.
pub(crate) struct CommitResult {
    pub(crate) changed: u64,
    pub(crate) removed: u64,
}

pub(crate) struct Guest<'a> {
    connection: &'a Connection,
    stop: StopHandle,
    caller_gone: &'a CancellationToken,
}

impl<'a> Guest<'a> {
    pub(crate) fn new(
        connection: &'a Connection,
        stop: StopHandle,
        caller_gone: &'a CancellationToken,
    ) -> Self {
        Self {
            connection,
            stop,
            caller_gone,
        }
    }

    async fn call(
        &self,
        request: Value,
        timeout: Duration,
        kill_on_disconnect: bool,
    ) -> Result<Value, CoreError> {
        let stdin = serde_json::to_vec(&request).map_err(|_| errors::desktop_failed())?;
        let command = Command::new("python3").arg("-I").arg("-c").arg(PROGRAM);
        let request = Request {
            command,
            limits: Limits {
                timeout,
                grace: Duration::ZERO,
            },
            capture: Capture {
                stdout: MAX_ANSWER_BYTES,
                stderr: KEEP_STDERR_BYTES,
            },
            stdin: Some(stdin),
            kill_on_disconnect,
        };
        let output = runner::run_raw(
            request,
            self.connection.clone(),
            self.stop.clone(),
            self.caller_gone.clone(),
        )
        .await?;
        let status = &output.status;
        if status.timed_out {
            return Err(errors::timeout_error());
        }
        let only_error = status.error.is_some()
            && status.code.is_none()
            && status.signal.is_none()
            && status.signal_number.is_none();
        if only_error {
            return Err(errors::no_python3());
        }
        if status.code != Some(0)
            || status.signal.is_some()
            || status.signal_number.is_some()
            || output.dropped > 0
            || output.stdout.total() > MAX_ANSWER_BYTES as u64
        {
            return Err(errors::desktop_failed());
        }
        let (text, cut) = output.stdout.finish();
        if cut {
            return Err(errors::desktop_failed());
        }
        let answer: Value = serde_json::from_str(&text).map_err(|_| errors::desktop_failed())?;
        parse_envelope(answer)
    }

    pub(crate) async fn begin(&self, source: &str, stage: &str) -> Result<(), CoreError> {
        self.call(
            json!({"op": "begin", "source": source, "stage": stage}),
            STEP_TIMEOUT,
            true,
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn compare(
        &self,
        stage: &str,
        file_count: usize,
    ) -> Result<Vec<usize>, CoreError> {
        let answer = self
            .call(json!({"op": "compare", "stage": stage}), STEP_TIMEOUT, true)
            .await?;
        let parsed: NeedAnswer =
            serde_json::from_value(answer).map_err(|_| errors::desktop_failed())?;
        let mut last: Option<usize> = None;
        for index in &parsed.need {
            if *index >= file_count {
                return Err(errors::desktop_failed());
            }
            if last.is_some_and(|value| *index <= value) {
                return Err(errors::desktop_failed());
            }
            last = Some(*index);
        }
        Ok(parsed.need)
    }

    pub(crate) async fn unpack(&self, stage: &str, need: &[usize]) -> Result<(), CoreError> {
        self.call(
            json!({"op": "unpack", "stage": stage, "need": need}),
            STEP_TIMEOUT,
            true,
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn commit(
        &self,
        source: &str,
        stage: &str,
        need: &[usize],
    ) -> Result<CommitResult, CoreError> {
        let answer = self
            .call(
                json!({"op": "commit", "stage": stage, "source": source, "need": need}),
                COMMIT_TIMEOUT,
                false,
            )
            .await?;
        let parsed: CommitAnswer =
            serde_json::from_value(answer).map_err(|_| errors::desktop_failed())?;
        if parsed.changed > need.len() as u64 {
            return Err(errors::desktop_failed());
        }
        Ok(CommitResult {
            changed: parsed.changed,
            removed: parsed.removed,
        })
    }

    pub(crate) async fn cleanup(&self, stage: &str) -> Result<(), CoreError> {
        self.call(
            json!({"op": "cleanup", "stage": stage}),
            CLEANUP_TIMEOUT,
            true,
        )
        .await?;
        Ok(())
    }
}

fn parse_envelope(answer: Value) -> Result<Value, CoreError> {
    if let Ok(ok) = serde_json::from_value::<OkAnswer>(answer.clone())
        && ok.ok
    {
        return Ok(ok.result);
    }
    if let Ok(err) = serde_json::from_value::<ErrAnswer>(answer)
        && !err.ok
    {
        return Err(match err.error.as_str() {
            "no_folder" => errors::no_folder(),
            "not_ours" => errors::not_ours(),
            "busy" => errors::busy(),
            "damaged" => errors::damaged(),
            "disk_full" => errors::computer_disk_full(),
            _ => errors::desktop_failed(),
        });
    }
    Err(errors::desktop_failed())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OkAnswer {
    ok: bool,
    result: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrAnswer {
    ok: bool,
    error: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NeedAnswer {
    need: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitAnswer {
    changed: u64,
    removed: u64,
}
