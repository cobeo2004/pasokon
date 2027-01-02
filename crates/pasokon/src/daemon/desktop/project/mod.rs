//! Copying, setting up and running a workspace's project on a desktop.

mod answer;
mod busy;
mod cleanup;
mod commands;
mod entry;
mod errors;
mod guest;
mod job;
mod launch;
mod listing;
pub(crate) mod manifest_file;
mod outcome;
mod pack;
mod person;
mod ready;
mod rules;
mod run;
mod scan;
pub(crate) mod server;
mod setup;
mod status;
mod sweep;
mod sync;
#[cfg(feature = "testing")]
mod test_limits;
mod timing;
mod workspace;

pub(crate) use timing::route_wait;

#[cfg(feature = "testing")]
pub use timing::ProjectTiming;

pub(crate) use setup::{project_setup, project_start};
pub(crate) use status::{project_status, project_stop};
pub(crate) use sync::{SyncArgs, project_sync};

pub(crate) use person::{person_setup, person_start, person_stop, person_sync};
pub(crate) use run::Accept;

#[cfg(feature = "testing")]
pub use test_limits::{set_route_wait_ms, set_test_limits};
