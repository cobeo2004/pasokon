//! Space backends and their shared contract.

#[cfg(feature = "testing")]
pub mod fake;
pub mod space_backend;
pub mod types;

pub use space_backend::SpaceBackend;
pub use types::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceRuntime, live_spaces,
};
