//! Pure rules and shared types for pasokon. No network, no Cua, no file system.

use serde::{Deserialize, Serialize};

/// Machine-readable error codes shared by the daemon, CLI, MCP server and UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    HumanInControl,
    TakeoverTimeout,
    SpaceBusy,
    SpaceNotFound,
    SpaceNotRunning,
    SpaceLimitReached,
    NotEnoughMemory,
    FileTooLarge,
    PathNotAllowed,
    DaemonNotRunning,
    VersionMismatch,
    BackendFailed,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_error_code_serializes_to_its_contract_name() {
        let cases = [
            (ErrorCode::HumanInControl, "human_in_control"),
            (ErrorCode::TakeoverTimeout, "takeover_timeout"),
            (ErrorCode::SpaceBusy, "space_busy"),
            (ErrorCode::SpaceNotFound, "space_not_found"),
            (ErrorCode::SpaceNotRunning, "space_not_running"),
            (ErrorCode::SpaceLimitReached, "space_limit_reached"),
            (ErrorCode::NotEnoughMemory, "not_enough_memory"),
            (ErrorCode::FileTooLarge, "file_too_large"),
            (ErrorCode::PathNotAllowed, "path_not_allowed"),
            (ErrorCode::DaemonNotRunning, "daemon_not_running"),
            (ErrorCode::VersionMismatch, "version_mismatch"),
            (ErrorCode::BackendFailed, "backend_failed"),
        ];
        assert_eq!(cases.len(), 12);
        for (code, name) in cases {
            assert_eq!(serde_json::to_value(code).unwrap(), json!(name));
            let back: ErrorCode = serde_json::from_value(json!(name)).unwrap();
            assert_eq!(back, code);
        }
    }
}
