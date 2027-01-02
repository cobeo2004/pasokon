//! Fetch Cua's pinned macOS image and gateway into our own Cua home.

mod attempt;
pub mod blob;
mod error;
mod files;
pub mod gateway;
mod job;
mod lock;
pub mod manifest;
pub mod pins;
mod registry;
mod room;
mod store;
mod token;
mod watch;

pub use error::FetchError;
pub use job::{Progress, fetch, is_complete};
pub use pins::Source;
