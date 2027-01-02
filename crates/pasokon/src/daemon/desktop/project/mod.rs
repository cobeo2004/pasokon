//! Copying a workspace's project into `/workspace` of a desktop.

mod busy;
mod cleanup;
mod errors;
mod guest;
mod listing;
mod pack;
mod rules;
mod scan;
mod sync;

pub(crate) use sync::SyncArgs;
pub(crate) use sync::project_sync;
