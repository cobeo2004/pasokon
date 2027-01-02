//! Remote computers reached by address and token.

pub mod address;
mod connect;
pub(crate) mod limits;
mod registry;
pub mod token;
pub mod trouble;

pub use connect::{check_new, connect};
pub(crate) use registry::CheckInput;
pub use registry::{Entry, Remotes};
pub use token::RemoteToken;
pub use trouble::Trouble;

/// Shortens remote time limits for tests.
#[cfg(feature = "testing")]
pub fn set_test_limits(
    connect_ms: u64,
    probe_ms: u64,
    desktop_ms: u64,
    new_ms: u64,
    check_ms: u64,
) {
    limits::set(connect_ms, probe_ms, desktop_ms, new_ms, check_ms);
}
