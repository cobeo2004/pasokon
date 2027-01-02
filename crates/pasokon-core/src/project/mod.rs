//! Project rules: manifest parsing, what is left out and the size limit.

mod exclude;
mod manifest;
mod ready_url;
mod size;

pub use exclude::{Left, left_out};
pub use manifest::{MAX_MANIFEST_BYTES, Manifest, parse_manifest};
pub use ready_url::ReadyUrl;
pub use size::check_project_size;
