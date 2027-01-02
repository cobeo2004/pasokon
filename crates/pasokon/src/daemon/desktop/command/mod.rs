//! Running commands on the desktop.

mod exec;
pub(crate) mod output;
pub(crate) mod runner;
pub(crate) mod start;
mod status;
mod stop;

pub(crate) use exec::{ExecArgs, exec};
pub(crate) use status::signal_name;
pub(crate) use stop::{Handle as StopHandle, handle as stop_handle, stop as stop_process};
