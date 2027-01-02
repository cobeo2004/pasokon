//! Pure rules and shared types for pasokon. No network, no Cua, no file system.

pub mod lease;
pub mod limits;
pub mod project;
pub mod registry;
pub mod shared;
pub mod vault;

pub use lease::{
    Actor, AgentRef, CallKind, Lease, MAX_NOTE_CHARS, MAX_REASON_CHARS, MAX_TAKEOVER_MS,
    MIN_TAKEOVER_MS, Note, Owner, PERSON_AGENT_ID, Request, Seen, WRITER_HOLD_MS, Writer,
};
pub use limits::{
    DockerMemory, Limits, LiveSpace, Power, RESERVE_MB, StartGate, check_file_size, should_pause,
};
pub use project::{
    Left, MAX_MANIFEST_BYTES, MAX_PORT, MIN_PORT, Manifest, ReadyUrl, blocked_program, check_port,
    check_project_size, left_out, parse_manifest,
};
pub use registry::{
    Backend, Binding, Guest, Reconciled, Runtime, STATE_VERSION, SpaceId, SpaceRecord, State,
    Synced, reconcile,
};
pub use shared::{CoreError, ErrorCode, Private};
pub use vault::{code, seconds_left};
