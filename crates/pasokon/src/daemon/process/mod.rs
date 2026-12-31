//! Starting, stopping and supervising the daemon process.

mod args;
mod environment;
mod folder;
mod lock;
pub(crate) mod mcp_file;
mod parent;
mod run;
mod shutdown;

pub(crate) use folder::resolve_data_dir;
pub use run::run_daemon;
