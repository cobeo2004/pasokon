//! In-memory Space backend for tests.

mod fake_backend;

pub use fake_backend::{Call, CreateHoldGuard, FakeBackend, Op};
