//! Project sync rules: what is left out and the size limit.

mod exclude;
mod size;

pub use exclude::{Left, left_out};
pub use size::check_project_size;
