//! The local HTTP server on loopback.

mod agent;
mod body;
mod error;
mod guard;
mod operator;
mod router;
pub(crate) mod wire;

pub use router::RunningServer;
