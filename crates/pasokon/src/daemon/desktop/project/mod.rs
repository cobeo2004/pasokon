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
mod scan;
mod server;
mod setup;
mod status;
mod sync;
mod timing;

#[cfg(feature = "testing")]
pub fn set_test_limits(
    command_each_ms: u64,
    command_all_ms: u64,
    ready_ms: u64,
    ready_runner_ms: u64,
    no_ready_ms: u64,
    watch_ms: u64,
    attach_ms: u64,
    stop_term_ms: u64,
    stop_kill_ms: u64,
    stop_poll_ms: u64,
) {
    timing::set(
        command_each_ms,
        command_all_ms,
        ready_ms,
        ready_runner_ms,
        no_ready_ms,
        watch_ms,
        attach_ms,
        stop_term_ms,
        stop_kill_ms,
        stop_poll_ms,
    );
}

pub(crate) use setup::{project_setup, project_start};
pub(crate) use status::{project_status, project_stop};
pub(crate) use sync::{SyncArgs, project_sync};
