use std::io::ErrorKind;

use bollard::errors::Error as DockerError;
use cua_sdk::CuaError;
use pasokon::backend::cua::errors::{
    InspectFailure, from_cua, from_docker, inspect_failure, is_not_found,
};
use pasokon_core::ErrorCode;

#[test]
fn docker_unreachable_gives_the_not_running_sentence_without_leaking_text() {
    let secret = "/Users/person/.cua token=TOKEN_SECRET_123";
    let io = DockerError::IOError {
        err: std::io::Error::new(ErrorKind::ConnectionRefused, secret),
    };
    let error = from_docker(&io);
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(
        error.message,
        "Docker is not running. Start Docker and try again."
    );
    assert!(!error.message.contains("TOKEN_SECRET_123"));
    assert!(!error.message.contains("/Users/person"));

    let socket = DockerError::SocketNotFoundError(secret.to_string());
    let error = from_docker(&socket);
    assert_eq!(
        error.message,
        "Docker is not running. Start Docker and try again."
    );
    assert!(!error.message.contains("TOKEN_SECRET_123"));
}

#[test]
fn cua_error_with_a_path_and_token_keeps_both_out_of_the_message() {
    let secret = "/Users/person/.cua/spaces-credentials.json token=TOKEN_SECRET_456";
    let error = from_cua(&CuaError::Internal(secret.to_string()));
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert!(!error.message.contains("TOKEN_SECRET_456"));
    assert!(!error.message.contains("/Users/person"));
    assert!(!error.message.contains("spaces-credentials"));

    let cancelled = from_cua(&CuaError::Cancelled(secret.to_string()));
    assert_eq!(cancelled.code, ErrorCode::BackendFailed);
    assert_eq!(cancelled.message, "The create was cancelled.");
    assert!(!cancelled.message.contains("TOKEN_SECRET_456"));

    let not_found = from_cua(&CuaError::NotFound(secret.to_string()));
    assert_eq!(not_found.code, ErrorCode::SpaceNotFound);
    assert!(!not_found.message.contains("TOKEN_SECRET_456"));
}

#[test]
fn docker_404_is_not_found_while_other_failures_are_not() {
    let missing = DockerError::DockerResponseServerError {
        status_code: 404,
        message: "secret text /tmp/private".into(),
    };
    let failed = DockerError::DockerResponseServerError {
        status_code: 500,
        message: "secret text /tmp/private".into(),
    };
    assert!(is_not_found(&missing));
    assert!(!is_not_found(&failed));
    let error = from_docker(&missing);
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
    assert!(!error.message.contains("secret"));
    let error = from_docker(&failed);
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert!(!error.message.contains("secret"));
}

#[test]
fn inspect_failures_only_skip_missing_containers() {
    let missing = DockerError::DockerResponseServerError {
        status_code: 404,
        message: "gone".into(),
    };
    let server = DockerError::DockerResponseServerError {
        status_code: 500,
        message: "boom".into(),
    };
    let timeout = DockerError::RequestTimeoutError;
    assert_eq!(inspect_failure(&missing), InspectFailure::Skip);
    assert_eq!(inspect_failure(&server), InspectFailure::Fail);
    assert_eq!(inspect_failure(&timeout), InspectFailure::Fail);
}
