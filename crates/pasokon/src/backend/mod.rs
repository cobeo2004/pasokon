//! Space backends and their shared contract.

pub mod cua;
#[cfg(feature = "testing")]
pub mod fake;
pub mod lume;
pub mod space_backend;
pub mod types;

pub use space_backend::SpaceBackend;
pub use types::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceLogs, SpaceRuntime, live_spaces,
};
