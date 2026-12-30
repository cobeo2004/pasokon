//! In-memory Space backend for tests.

mod controls;
mod fake_backend;
mod state;

pub use controls::{Call, CreateHoldGuard, Op};
pub use fake_backend::FakeBackend;
