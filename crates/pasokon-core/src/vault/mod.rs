//! Saved-secret rules: one-time codes from authenticator secrets.

mod totp;

pub use totp::{code, seconds_left};
