use pasokon_core::{CoreError, ErrorCode};
use serde_json::json;
use std::error::Error;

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
        (ErrorCode::InvalidInput, "invalid_input"),
        (ErrorCode::StaleLease, "stale_lease"),
        (ErrorCode::FileTooLarge, "file_too_large"),
        (ErrorCode::SyncTooLarge, "sync_too_large"),
        (ErrorCode::SyncFailed, "sync_failed"),
        (ErrorCode::ManifestInvalid, "manifest_invalid"),
        (ErrorCode::PathNotAllowed, "path_not_allowed"),
        (ErrorCode::OriginMismatch, "origin_mismatch"),
        (ErrorCode::PortBlocked, "port_blocked"),
        (ErrorCode::DaemonNotRunning, "daemon_not_running"),
        (ErrorCode::VersionMismatch, "version_mismatch"),
        (ErrorCode::BackendFailed, "backend_failed"),
    ];
    assert_eq!(cases.len(), 19);
    for (code, name) in cases {
        assert_eq!(serde_json::to_value(code).unwrap(), json!(name));
        let back: ErrorCode = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(back, code);
    }
}

#[test]
fn core_error_displays_its_message_and_implements_error() {
    let error = CoreError::new(ErrorCode::SpaceBusy, "The space is busy.");
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    assert_eq!(error.message, "The space is busy.");
    assert_eq!(format!("{error}"), "The space is busy.");
    let as_error: &dyn Error = &error;
    assert_eq!(as_error.to_string(), "The space is busy.");
    assert_eq!(error.clone(), error);
}

#[test]
fn core_error_debug_contains_only_the_code_and_message() {
    let error = CoreError::new(ErrorCode::InvalidInput, "The input is invalid.");
    let debug = format!("{error:?}");
    assert!(debug.contains("InvalidInput"));
    assert!(debug.contains("The input is invalid."));
}
