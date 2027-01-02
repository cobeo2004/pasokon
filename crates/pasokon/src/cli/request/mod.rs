//! Turning a parsed command into a tool name, JSON arguments and a time limit.

mod browser;
mod control;
mod desktop;
mod files;
mod prepare;
mod project;

pub use control::exec_limit;
pub use prepare::{Action, PrepareError, Prepared, prepare};

pub(crate) use project::sync_args;
