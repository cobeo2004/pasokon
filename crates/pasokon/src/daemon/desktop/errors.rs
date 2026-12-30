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
