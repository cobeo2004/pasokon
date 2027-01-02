//! Project rules: manifest parsing, what is left out, the size limit and the Mac port.

mod exclude;
mod manifest;
mod port;
mod ready_url;
mod size;

pub use exclude::{Left, left_out};
pub use manifest::{MAX_MANIFEST_BYTES, Manifest, parse_manifest};
pub use port::{MAX_PORT, MIN_PORT, blocked_program, check_port};
pub use ready_url::ReadyUrl;
pub use size::check_project_size;
