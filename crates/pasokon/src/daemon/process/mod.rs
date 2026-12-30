//! Starting, stopping and supervising the daemon process.

mod args;
mod environment;
mod folder;
mod lock;
mod parent;
mod run;
mod shutdown;

pub use run::run_daemon;
