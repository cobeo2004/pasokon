//! Running commands on the desktop.

mod exec;
mod output;
pub(crate) mod runner;
mod start;
mod status;
mod stop;

pub(crate) use exec::exec;
pub(crate) use stop::{Handle as StopHandle, handle as stop_handle, stop as stop_process};
