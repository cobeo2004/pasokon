//! Running commands on the desktop.

mod exec;
mod output;
mod start;
mod status;
mod stop;

pub(crate) use exec::exec;
