//! Copying, setting up and running a workspace's project on a desktop.

mod answer;
mod busy;
mod cleanup;
mod commands;
mod errors;
mod guest;
mod job;
mod launch;
mod listing;
mod manifest_file;
mod pack;
mod ready;
mod rules;
mod scan;
mod server;
mod setup;
mod status;
mod sweep;
mod sync;
#[cfg(feature = "testing")]
mod test_limits;
mod timing;

#[cfg(feature = "testing")]
pub use timing::ProjectTiming;

pub(crate) use setup::{project_setup, project_start};
pub(crate) use status::{project_status, project_stop};
pub(crate) use sync::{SyncArgs, project_sync};

#[cfg(feature = "testing")]
pub use test_limits::set_test_limits;
