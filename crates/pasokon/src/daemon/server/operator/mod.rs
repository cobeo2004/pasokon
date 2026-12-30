//! Operator-facing route handlers.

mod control;
mod orphans;
mod settings;
mod snapshot;
mod spaces;
mod workspaces;

pub(crate) use control::{hand_back_control, take_control};
pub(crate) use orphans::run_orphan;
pub(crate) use settings::put_settings;
pub(crate) use snapshot::get_snapshot;
pub(crate) use spaces::{create_space, run_space};
pub(crate) use workspaces::{remove_workspace, sync_workspaces};
