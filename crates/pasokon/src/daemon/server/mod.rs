//! The local HTTP server on loopback.

pub(crate) mod agent;
mod body;
mod clipboard_default;
mod error;
mod external;
mod guard;
mod operator;
pub(crate) mod paths;
mod router;
mod start;
pub(crate) mod wire;

pub use start::RunningServer;
