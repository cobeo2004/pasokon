//! The takeover lease: control, requests, writer pen and notes.

mod calls;
mod control;
mod state;
mod types;

pub use state::Lease;
pub use types::{
    AgentRef, CallKind, MAX_NOTE_CHARS, MAX_REASON_CHARS, MAX_TAKEOVER_MS, MIN_TAKEOVER_MS, Note,
    Owner, Request, Seen, WRITER_HOLD_MS, Writer,
};
