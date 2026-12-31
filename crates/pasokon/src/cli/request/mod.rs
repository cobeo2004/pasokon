//! Turning a parsed command into a tool name, JSON arguments and a time limit.

mod browser;
mod control;
mod desktop;
mod files;
mod prepare;

#[cfg(feature = "testing")]
pub use control::exec_limit;
pub use prepare::{Action, PrepareError, Prepared, prepare};
