//! Public hub value types and shared error helpers.

use std::fmt;

use pasokon_core::{CoreError, ErrorCode, Private, Request, Seen, SpaceId};
use tokio::sync::oneshot;

use super::project_view::ProjectSnapshot;
use crate::backend::CreateProgress;

/// An operation that can be running on a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Creating a new desktop container.
    Create,
    /// Starting a stopped or paused desktop.
    Start,
    /// Pausing a running desktop.
    Pause,
    /// Stopping a desktop and freeing its memory.
    Stop,
    /// Stopping and then starting a desktop.
    Restart,
    /// Recreating a desktop with the same identity.
    Reset,
    /// Deleting the desktop container and record.
    Delete,
}

impl Operation {
    /// Returns the lowercase name of the operation.
    pub fn name(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Start => "start",
            Self::Pause => "pause",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Reset => "reset",
            Self::Delete => "delete",
        }
    }
}

/// The status of one Space as shown in a snapshot.
#[derive(Debug, Clone, PartialEq)]
pub enum SpaceStatus {
    /// The desktop is running.
    Running,
    /// The desktop is paused, and the flag says whether a person paused it.
    Paused {
        /// Whether a person paused this desktop.
        by_person: bool,
    },
    /// The desktop is stopped and holds no memory.
    Stopped,
    /// An operation is running on the desktop.
    Busy {
        /// The operation in progress.
        op: Operation,
        /// Create progress when making a desktop.
        detail: Option<CreateProgress>,
    },
    /// The last operation failed, or the desktop container is missing.
    Failed {
        /// A plain sentence describing the failure.
        message: String,
    },
}

/// The result of waiting for a person to answer a takeover request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakeoverState {
    /// The request is still waiting for a person.
    Waiting {
        /// When the request stops waiting, in milliseconds since 1970.
        expires_at: u64,
    },
    /// A person is in control.
    HumanInControl {
        /// Whether the request ran out of time instead of a person taking control.
        timed_out: bool,
    },
    /// Control was handed back to an agent, with any notes for that agent.
    AgentInControl {
        /// The notes delivered to the calling agent.
        notes: Vec<Private>,
    },
}

/// The state of a takeover check with the lease epoch from the same evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoverAnswer {
    /// The takeover state.
    pub state: TakeoverState,
    /// The lease epoch when the state was read.
    pub epoch: u64,
}

/// The result of a person taking control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeOutcome {
    /// The lease epoch after taking control.
    pub epoch: u64,
    /// Whether the new control state was saved to disk.
    pub saved: bool,
    /// Why starting a paused desktop was refused, if it was.
    pub start_error: Option<CoreError>,
}

/// A handle for awaiting a Space operation that runs in the background.
pub struct OperationHandle {
    id: SpaceId,
    receiver: oneshot::Receiver<Result<(), CoreError>>,
}

impl OperationHandle {
    pub(super) fn new(id: SpaceId, receiver: oneshot::Receiver<Result<(), CoreError>>) -> Self {
        Self { id, receiver }
    }

    /// Returns the id of the Space this operation runs on.
    pub fn space_id(&self) -> SpaceId {
        self.id
    }

    /// Waits for the operation to finish and returns its result.
    pub async fn wait(self) -> Result<(), CoreError> {
        match self.receiver.await {
            Ok(result) => result,
            Err(_) => Err(operation_panicked()),
        }
    }
}

/// One workspace binding as shown in a snapshot, with its path hidden from debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct BindingView {
    /// The Orca workspace id.
    pub workspace_id: String,
    /// The workspace name.
    pub name: String,
    /// The absolute workspace path.
    pub path: String,
}

impl fmt::Debug for BindingView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BindingView")
            .field("workspace_id", &self.workspace_id)
            .field("name", &self.name)
            .field("path", &"[private]")
            .finish()
    }
}

/// The lease details shown in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseView {
    /// The party that controls the Space.
    pub owner: pasokon_core::Owner,
    /// The current lease epoch.
    pub epoch: u64,
    /// When the current owner took control, in milliseconds since 1970.
    pub since: u64,
    /// The pending request for a person, if any.
    pub request: Option<Request>,
    /// The last agent call seen, if any.
    pub last_agent: Option<Seen>,
    /// The agent holding the writer pen at snapshot time, if any.
    pub pen_holder: Option<String>,
}

/// One Space as shown in a snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct SpaceView {
    /// The Space id.
    pub id: SpaceId,
    /// The Space display name.
    pub name: String,
    /// The backend that runs the Space.
    pub backend: pasokon_core::Backend,
    /// The guest operating system.
    pub guest: pasokon_core::Guest,
    /// The bound workspace, if any.
    pub binding: Option<BindingView>,
    /// The last bound workspace name after removal, if any.
    pub removed_workspace: Option<String>,
    /// The Space control lease.
    pub lease: LeaseView,
    /// The current status.
    pub status: SpaceStatus,
    /// When the Space last had activity, in milliseconds since 1970.
    pub last_active_at: u64,
    /// Memory assigned to the Space, in MB.
    pub memory_mb: u64,
    /// The project state of the Space.
    pub project: ProjectSnapshot,
    /// The Mac port open for this Space, if any.
    pub host_port: Option<u16>,
}

/// Everything the hub can report at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct HubSnapshot {
    /// Every saved Space, ordered by id.
    pub spaces: Vec<SpaceView>,
    /// Container runtimes with no saved Space.
    pub orphans: Vec<pasokon_core::Runtime>,
    /// How many Spaces are running.
    pub running: u32,
    /// The configured maximum number of running Spaces.
    pub max_running: u32,
    /// The last backend listing error, if any.
    pub backend_error: Option<String>,
    /// Whether a refused state file was set aside at startup.
    pub state_set_aside: bool,
}

pub(crate) fn save_failed() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The change could not be saved.")
}

pub(crate) fn space_not_found_error() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")
}

pub(crate) fn space_not_running_error() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotRunning, "The space is not running.")
}

pub(crate) fn person_paused_error() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotRunning, "A person paused this desktop.")
}

pub(crate) fn space_busy_error() -> CoreError {
    CoreError::new(ErrorCode::SpaceBusy, "The space is busy.")
}

pub(crate) fn human_in_control_error() -> CoreError {
    CoreError::new(ErrorCode::HumanInControl, "Human is in control.")
}

pub(crate) fn daemon_not_running_error() -> CoreError {
    CoreError::new(ErrorCode::DaemonNotRunning, "pasokon is closing.")
}

pub(crate) fn operation_panicked() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The operation stopped unexpectedly.",
    )
}

pub(crate) fn cancelled_create_error() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The create was cancelled.")
}

pub(crate) fn missing_desktop_message() -> &'static str {
    "This desktop is missing. Reset or delete it."
}
