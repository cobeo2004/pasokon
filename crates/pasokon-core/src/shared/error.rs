//! Error codes and the error type shared by every pasokon-core rule.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Machine-readable error codes shared by the daemon, CLI, MCP server and UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// A person holds control of the Space.
    HumanInControl,
    /// A request for human takeover timed out.
    TakeoverTimeout,
    /// Another agent is changing the Space.
    SpaceBusy,
    /// No Space matched the request.
    SpaceNotFound,
    /// The Space is not running.
    SpaceNotRunning,
    /// The running Space limit has been reached.
    SpaceLimitReached,
    /// Docker does not have enough free memory for the start.
    NotEnoughMemory,
    /// The supplied input is not valid.
    InvalidInput,
    /// The lease epoch or owner no longer matches.
    StaleLease,
    /// A file exceeds the maximum transfer size.
    FileTooLarge,
    /// A project exceeds the maximum sync size.
    SyncTooLarge,
    /// A project sync failed.
    SyncFailed,
    /// `.pasokon.json` is missing or not valid.
    ManifestInvalid,
    /// A path is outside the allowed workspace.
    PathNotAllowed,
    /// The open page is not at the login's address.
    OriginMismatch,
    /// A port is reserved or used by a protected program or service.
    PortBlocked,
    /// The pasokon daemon is not running.
    DaemonNotRunning,
    /// The client and daemon versions differ.
    VersionMismatch,
    /// The backend could not complete the operation.
    BackendFailed,
}

/// An error with a contract error code and a plain safety message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreError {
    /// The machine-readable error code.
    pub code: ErrorCode,
    /// A plain sentence safe to show or log.
    pub message: String,
}

impl CoreError {
    /// Creates an error with the given code and message.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CoreError {}
