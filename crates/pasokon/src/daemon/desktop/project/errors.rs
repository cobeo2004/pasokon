//! Fixed errors for a project sync.

use pasokon_core::{CoreError, ErrorCode};

use crate::daemon::desktop::errors as desktop;
use crate::daemon::hub::space_busy_error;

/// A failed step, or a change on the Mac that starts the sync again.
pub(crate) enum StepError {
    /// A fixed error to answer.
    Failed(CoreError),
    /// The project changed while it was being read.
    Changed,
}

impl From<CoreError> for StepError {
    fn from(error: CoreError) -> Self {
        Self::Failed(error)
    }
}

fn sync_failed(message: &str) -> CoreError {
    CoreError::new(ErrorCode::SyncFailed, message)
}

pub(crate) fn no_workspace() -> CoreError {
    CoreError::new(
        ErrorCode::PathNotAllowed,
        crate::daemon::hub::NO_WORKSPACE_MESSAGE,
    )
}

pub(crate) fn no_folder() -> CoreError {
    sync_failed("/workspace could not be made on this computer.")
}

pub(crate) fn not_ours() -> CoreError {
    sync_failed(
        "/workspace on this computer holds files that did not come from a sync. Move them away first.",
    )
}

pub(crate) fn damaged() -> CoreError {
    sync_failed("The copy arrived damaged. Try again.")
}

pub(crate) fn computer_disk_full() -> CoreError {
    sync_failed("The computer's disk is full.")
}

pub(crate) fn no_python3() -> CoreError {
    sync_failed("This computer has no python3, which a sync needs.")
}

pub(crate) fn rules_unreadable() -> CoreError {
    sync_failed("A .gitignore of this project could not be read, so nothing was copied.")
}

pub(crate) fn no_project_folder() -> CoreError {
    desktop::path_not_allowed()
}

pub(crate) fn kept_changing() -> CoreError {
    sync_failed("The project kept changing while it was copied. Try again.")
}

pub(crate) fn busy() -> CoreError {
    space_busy_error()
}

pub(crate) fn desktop_failed() -> CoreError {
    desktop::desktop_failed()
}

pub(crate) fn timeout_error() -> CoreError {
    desktop::timeout_error()
}

pub(crate) fn caller_gone_error() -> CoreError {
    desktop::caller_gone_error()
}

pub(crate) fn local_io() -> CoreError {
    desktop::local_io()
}

pub(crate) fn manifest_invalid(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorCode::ManifestInvalid, message)
}

pub(crate) fn manifest_unreadable() -> CoreError {
    manifest_invalid(super::manifest_file::UNREADABLE)
}

pub(crate) fn manifest_invalid_list(details: &[String]) -> CoreError {
    manifest_invalid(format!(
        "{}{}",
        super::manifest_file::INVALID_PREFIX,
        details.join(" ")
    ))
}

pub(crate) fn no_manifest() -> CoreError {
    manifest_invalid(
        "This project has no .pasokon.json, so there is nothing to set up. project_sync copies it without one.",
    )
}

pub(crate) fn no_start_command() -> CoreError {
    manifest_invalid(".pasokon.json has no start command.")
}

pub(crate) fn not_copied(person: bool) -> CoreError {
    if person {
        sync_failed("Press Sync first.")
    } else {
        sync_failed("The project was not copied yet. Use project_setup.")
    }
}

const OTHER_PROJECT_PERSON: &str = "This computer holds another project. Press Sync to replace it.";
const OTHER_PROJECT_AGENT: &str =
    "This computer holds another project. Use project_sync to replace it.";

pub(crate) fn other_project(person: bool) -> CoreError {
    sync_failed(if person {
        OTHER_PROJECT_PERSON
    } else {
        OTHER_PROJECT_AGENT
    })
}

pub(crate) fn is_other_project(error: &CoreError) -> bool {
    error.code == ErrorCode::SyncFailed
        && (error.message == OTHER_PROJECT_PERSON || error.message == OTHER_PROJECT_AGENT)
}

pub(crate) fn person_cancelled() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "A person cancelled this run.")
}
