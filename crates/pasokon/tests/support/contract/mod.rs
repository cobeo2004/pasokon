//! The contract every Space backend must pass.

mod cancel;
mod create;
mod helpers;
mod rules;

pub use helpers::random_space_id;
pub use rules::check_all;
