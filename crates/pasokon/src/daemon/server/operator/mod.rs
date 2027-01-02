//! Operator-facing route handlers.

mod clipboard;
mod control;
mod external;
mod input;
mod logs;
mod orphans;
mod port;
mod project;
mod settings;
mod snapshot;
mod spaces;
mod viewer;
mod workspaces;

pub(crate) use clipboard::{fetch_clipboard, send_clipboard};
pub(crate) use control::{hand_back_control, take_control};
pub(crate) use external::prepare_external;
pub(crate) use input::person_input;
pub(crate) use logs::get_logs;
pub(crate) use orphans::run_orphan;
pub(crate) use port::put_port;
pub(crate) use project::{project_output, run_project};
pub(crate) use settings::put_settings;
pub(crate) use snapshot::get_snapshot;
pub(crate) use spaces::{create_space, put_remote_token, run_space};
pub(crate) use viewer::{open_viewer, request_key, set_profile};
pub(crate) use workspaces::{remove_workspace, sync_workspaces};
