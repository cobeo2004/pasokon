//! The local HTTP server on loopback.

pub(crate) mod agent;
mod body;
mod error;
mod guard;
mod operator;
pub(crate) mod paths;
mod router;
pub(crate) mod wire;

pub use router::RunningServer;
