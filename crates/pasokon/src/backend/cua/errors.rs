//! Fixed, safe CoreError messages for Cua and Docker failures.

use bollard::errors::Error as DockerError;
use cua_sdk::CuaError;
use pasokon_core::{CoreError, ErrorCode};

/// How the container list treats a failed inspect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectFailure {
    /// The container vanished meanwhile; skip it.
    Skip,
    /// Any other inspect failure fails the whole list.
    Fail,
}

/// Maps a Cua error to a fixed sentence, never using Cua's own text.
pub fn from_cua(error: &CuaError) -> CoreError {
    match error {
        CuaError::InvalidArgument(_) | CuaError::InvalidPlacement(_) => {
            CoreError::new(ErrorCode::InvalidInput, "The request is not valid.")
        }
        CuaError::NotFound(_) => CoreError::new(ErrorCode::SpaceNotFound, "Space not found."),
        CuaError::Cancelled(_) => create_cancelled(),
        CuaError::Timeout(_) => {
            CoreError::new(ErrorCode::BackendFailed, "The operation timed out.")
        }
        CuaError::HostCapacity(_) => CoreError::new(
            ErrorCode::NotEnoughMemory,
            "The computer does not have enough memory for this desktop.",
        ),
        CuaError::SpacesdNotAvailable(_) => CoreError::new(
            ErrorCode::BackendFailed,
            "The desktop service is not available.",
        ),
        CuaError::Unauthenticated(_) | CuaError::PermissionDenied(_) => CoreError::new(
            ErrorCode::BackendFailed,
            "The desktop service refused the request.",
        ),
        CuaError::Unsupported(_) | CuaError::CapabilityMissing(_) => CoreError::new(
            ErrorCode::BackendFailed,
            "This desktop does not support the operation.",
        ),
        CuaError::InsufficientDisk(_) => CoreError::new(
            ErrorCode::BackendFailed,
            "The computer does not have enough disk space.",
        ),
        _ => CoreError::new(ErrorCode::BackendFailed, "The desktop operation failed."),
    }
}

/// Maps a Docker error to a fixed sentence, never using Docker's own text.
pub fn from_docker(error: &DockerError) -> CoreError {
    match error {
        DockerError::IOError { err } => match err.kind() {
            std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::NotFound
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::BrokenPipe => docker_not_running(),
            _ => CoreError::new(
                ErrorCode::BackendFailed,
                "Docker could not complete the operation.",
            ),
        },
        DockerError::HyperResponseError { .. }
        | DockerError::HyperLegacyError { .. }
        | DockerError::RequestTimeoutError
        | DockerError::SocketNotFoundError(_)
        | DockerError::UnsupportedURISchemeError { .. } => docker_not_running(),
        DockerError::DockerResponseServerError { status_code, .. } => {
            if *status_code == 404 {
                CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")
            } else {
                CoreError::new(
                    ErrorCode::BackendFailed,
                    "Docker could not complete the operation.",
                )
            }
        }
        _ => CoreError::new(
            ErrorCode::BackendFailed,
            "Docker could not complete the operation.",
        ),
    }
}

/// Returns whether a Docker error means the container vanished.
pub fn is_not_found(error: &DockerError) -> bool {
    matches!(
        error,
        DockerError::DockerResponseServerError {
            status_code: 404,
            ..
        }
    )
}

/// Decides whether the list may skip a failed inspect.
pub fn inspect_failure(error: &DockerError) -> InspectFailure {
    if is_not_found(error) {
        InspectFailure::Skip
    } else {
        InspectFailure::Fail
    }
}

pub(crate) fn create_cancelled() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The create was cancelled.")
}

pub(crate) fn docker_not_running() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "Docker is not running. Start Docker and try again.",
    )
}
