//! Resource limits, Space power states, the start gate, file size and idle rules.

mod files;
mod idle;
mod settings;
mod start_gate;

pub use files::check_file_size;
pub use idle::should_pause;
pub use settings::Limits;
pub use start_gate::{DockerMemory, LiveSpace, Power, RESERVE_MB, StartGate};
