//! Pure rules and shared types for pasokon. No network, no Cua, no file system.

/// Error codes and the error type shared across pasokon.
pub mod error;
/// The idle pause rule.
pub mod idle;
/// The takeover lease, requests, writer pen and notes.
pub mod lease;
/// Resource limits, the start gate and file size checks.
pub mod limits;
/// The private string wrapper.
pub mod private;
/// Space ids, saved state, workspace bindings and reconciliation.
pub mod registry;

pub use error::{CoreError, ErrorCode};
pub use idle::should_pause;
pub use lease::{
    AgentRef, CallKind, Lease, MAX_NOTE_CHARS, MAX_REASON_CHARS, MAX_TAKEOVER_MS, MIN_TAKEOVER_MS,
    Note, Owner, Request, Seen, WRITER_HOLD_MS, Writer,
};
pub use limits::{DockerMemory, Limits, LiveSpace, Power, RESERVE_MB, StartGate, check_file_size};
pub use private::Private;
pub use registry::{
    Backend, Binding, Guest, Reconciled, Runtime, STATE_VERSION, SpaceId, SpaceRecord, State,
    reconcile,
};
