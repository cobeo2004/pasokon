//! The hub: records, operations, control and snapshots.

mod cancel;
mod close;
mod control;
mod create;
mod delete;
mod finish;
mod logs;
mod orphans;
pub(crate) mod person;
mod port;
mod port_support;
mod power;
mod project;
mod project_live;
mod project_route;
mod project_saved;
mod project_types;
mod project_view;
mod reconcile;
mod remote;
mod remote_checks;
mod settings;
mod start;
mod state;
mod takeover;
mod types;
mod view;
mod workspaces;

pub(crate) use project_route::PersonWorkspaceNeed;
pub(crate) use project_saved::CommitReport;
pub(crate) use project_types::NO_WORKSPACE_MESSAGE;
pub use project_types::{
    FailureView, JobBy, JobStep, JobView, ManifestView, OutputView, ServerView,
};
pub use project_view::{FailureSnapshot, ProjectSnapshot, SyncedView};
pub use state::Hub;
pub use types::{
    BindingView, HubSnapshot, LeaseView, Operation, OperationHandle, SpaceStatus, SpaceView,
    TakeOutcome, TakeoverAnswer, TakeoverState,
};
pub(crate) use view::ViewerSpace;

pub(crate) use remote::is_remote;
pub(crate) use state::{Inner, RunningCall};
pub(crate) use types::{
    daemon_not_running_error, human_in_control_error, person_paused_error, space_busy_error,
    space_not_found_error, space_not_running_error,
};
