//! Job answers and errors, with the failure and output kept for the snapshot.

use std::fmt;

use pasokon_core::CoreError;
use serde_json::Value;

use crate::daemon::hub::{FailureView, OutputView};
use crate::daemon::log;

/// A job that returned a normal answer, possibly with a failed command or server.
pub(crate) struct JobAnswer {
    pub(crate) value: Value,
    pub(crate) failure: Option<FailureView>,
    pub(crate) output: Option<OutputView>,
}

impl fmt::Debug for JobAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JobAnswer([private])")
    }
}

/// A job that ended with an error.
pub(crate) struct JobError {
    pub(crate) error: CoreError,
    pub(crate) failure: Option<FailureView>,
    pub(crate) output: Option<OutputView>,
}

impl fmt::Debug for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JobError([private])")
    }
}

impl From<CoreError> for JobError {
    fn from(error: CoreError) -> Self {
        Self {
            failure: Some(failure_from_error(&error)),
            error,
            output: None,
        }
    }
}

/// Makes a failure view from a fixed core error.
pub(crate) fn failure_from_error(error: &CoreError) -> FailureView {
    FailureView {
        code: log::code_name(error.code),
        message: error.message.clone(),
        details: Vec::new(),
    }
}

/// Makes the manifest failure view that keeps the parser's sentences in details.
pub(crate) fn manifest_failure(details: Vec<String>) -> FailureView {
    FailureView {
        code: "manifest_invalid",
        message: "The .pasokon.json of this project is not valid.".to_string(),
        details,
    }
}

/// Splits kept output text into private lines.
pub(crate) fn output_view(text: &str, truncated: bool) -> OutputView {
    OutputView {
        lines: text.lines().map(str::to_string).collect(),
        truncated,
    }
}

/// Why a setup command failed.
pub(crate) enum CommandCause {
    /// It exited with this code.
    Exit(i32),
    /// A signal ended it.
    Signal,
    /// Its time limit ended it.
    Timeout,
}

/// Builds the setup command failure sentence.
pub(crate) fn setup_failure(index_zero: usize, total: usize, cause: CommandCause) -> FailureView {
    let index = index_zero.saturating_add(1);
    let message = match cause {
        CommandCause::Exit(code) => {
            format!("Setup command {index} of {total} failed with exit code {code}.")
        }
        CommandCause::Signal => {
            format!("Setup command {index} of {total} was ended by a signal.")
        }
        CommandCause::Timeout => {
            format!("Setup command {index} of {total} took too long and was stopped.")
        }
    };
    FailureView {
        code: "setup_failed",
        message,
        details: Vec::new(),
    }
}

/// Why the dev server did not become ready.
pub(crate) enum ServerCause {
    /// It exited, with this code if it had one.
    Exited(Option<i32>),
    /// It still ran after the ready wait ended.
    Timeout,
}

/// Builds the server failure sentence.
pub(crate) fn server_failure(cause: ServerCause) -> FailureView {
    let message = match cause {
        ServerCause::Exited(Some(code)) => format!("The server stopped with exit code {code}."),
        ServerCause::Exited(None) => "The server stopped.".to_string(),
        ServerCause::Timeout => {
            "The server did not answer at its ready address within 2 minutes.".to_string()
        }
    };
    FailureView {
        code: "server_failed",
        message,
        details: Vec::new(),
    }
}
