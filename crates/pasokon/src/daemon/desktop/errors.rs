//! Fixed, safe sentences for desktop client errors.

use cua_spacesd_client::Error as ClientError;
use pasokon_core::{CoreError, ErrorCode};

const WINDOW_MISSING: &str = "That window is not there any more. List the windows again.";
const INVALID: &str = "The request is not valid.";
const TIMEOUT: &str = "The desktop did not answer in time.";
const FAILED: &str = "The desktop could not do that.";

const INVALID_ARGUMENT: i32 = 3;
const UNAVAILABLE: i32 = 14;

pub(crate) fn invalid_input() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, INVALID)
}

pub(crate) fn window_missing() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, WINDOW_MISSING)
}

pub(crate) fn timeout_error() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, TIMEOUT)
}

pub(crate) fn desktop_failed() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, FAILED)
}

pub(crate) fn caller_gone_error() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The caller went away.")
}

pub(crate) fn file_not_found() -> CoreError {
    CoreError::new(
        ErrorCode::InvalidInput,
        "There is no such file or folder on the desktop.",
    )
}

pub(crate) fn is_folder() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "That is a folder.")
}

pub(crate) fn not_folder() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "That is not a folder.")
}

pub(crate) fn permission_denied() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "The desktop does not allow that.")
}

pub(crate) fn already_there() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "There is already a file there.")
}

pub(crate) fn disk_full() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The desktop's disk is full.")
}

pub(crate) fn local_disk_full() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "This Mac's disk is full.")
}

pub(crate) fn local_io() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "This Mac could not read or write that file.",
    )
}

pub(crate) fn path_not_allowed() -> CoreError {
    CoreError::new(
        ErrorCode::PathNotAllowed,
        "That path is outside the workspace.",
    )
}

pub(crate) fn file_from_client(error: &ClientError) -> CoreError {
    match error {
        ClientError::PathNotFound(_) => file_not_found(),
        ClientError::IsADirectory(_) => is_folder(),
        ClientError::NotADirectory(_) => not_folder(),
        ClientError::PermissionDenied(_) => permission_denied(),
        ClientError::PathExists(_) => already_there(),
        ClientError::DiskFull(_) => disk_full(),
        ClientError::Io(io) if io.kind() == std::io::ErrorKind::AlreadyExists => already_there(),
        ClientError::Io(_) => local_io(),
        ClientError::Timeout(_) => timeout_error(),
        _ => desktop_failed(),
    }
}

pub(crate) fn from_client(error: &ClientError) -> CoreError {
    match error {
        ClientError::StaleHandle(_) | ClientError::TargetUnavailable(_) => window_missing(),
        ClientError::Rpc(details) if details.code == INVALID_ARGUMENT => invalid_input(),
        ClientError::Timeout(_) => timeout_error(),
        _ => desktop_failed(),
    }
}

pub(crate) fn drops_connection(error: &ClientError) -> bool {
    match error {
        ClientError::Transport(_)
        | ClientError::SpacesdNotAvailable { .. }
        | ClientError::Unauthenticated(_)
        | ClientError::Timeout(_) => true,
        ClientError::Rpc(details) => details.code == UNAVAILABLE,
        _ => false,
    }
}
