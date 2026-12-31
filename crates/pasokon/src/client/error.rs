//! The client error type shared by every client call.

use std::fmt;

pub(crate) const LOST_MESSAGE: &str =
    "The service stopped before it answered. The action may have happened.";
pub(crate) const TIMED_OUT_MESSAGE: &str =
    "The service did not answer in time. The action may have happened.";

/// A command failure with a machine-readable code and a safe sentence.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientError {
    /// The contract error code.
    pub code: String,
    /// A plain sentence safe to show to a person.
    pub message: String,
}

impl ClientError {
    /// Builds a client error from a code and a message.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// True when the request was cut off or timed out after it went out.
    pub(crate) fn is_lost_or_timed_out(&self) -> bool {
        self.code == "backend_failed"
            && (self.message == LOST_MESSAGE || self.message == TIMED_OUT_MESSAGE)
    }
}

impl fmt::Debug for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientError")
            .field("code", &self.code)
            .field("message", &self.message)
            .finish()
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for ClientError {}
