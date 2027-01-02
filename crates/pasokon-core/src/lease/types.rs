//! Lease value types and constants.

use crate::shared::Private;
use serde::{Deserialize, Serialize};

/// How long the writer pen lasts after the last change, in milliseconds.
pub const WRITER_HOLD_MS: u64 = 30_000;

/// The maximum number of characters in a takeover reason.
pub const MAX_REASON_CHARS: usize = 500;

/// The maximum number of characters in a hand-back note.
pub const MAX_NOTE_CHARS: usize = 2_000;

/// The shortest allowed takeover timeout, in milliseconds.
pub const MIN_TAKEOVER_MS: u64 = 1_000;

/// The longest allowed takeover timeout, in milliseconds.
pub const MAX_TAKEOVER_MS: u64 = 3_600_000;

/// The party that controls a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    /// An agent holds control.
    Agent,
    /// An agent asked a person to take control.
    AgentRequestedHuman,
    /// A person holds control.
    Human,
}

/// Identifies an agent process driving a Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRef {
    /// The agent process id or `PASOKON_AGENT_ID` value.
    pub id: String,
    /// A human-readable agent label.
    pub label: String,
}

/// An agent's pending request for a person to take control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// The agent that asked for a person.
    pub agent: AgentRef,
    /// The agent's private reason for asking.
    pub reason: Private,
    /// When the request was made, in milliseconds since 1970.
    pub requested_at: u64,
    /// When the request stops waiting, in milliseconds since 1970.
    pub expires_at: u64,
    /// Whether the request is still waiting for a person.
    pub waiting: bool,
}

/// The last agent call seen on a Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// The agent that made the call.
    pub agent: AgentRef,
    /// When the call happened, in milliseconds since 1970.
    pub at: u64,
}

/// The agent currently holding the writer pen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Writer {
    /// The id of the agent holding the pen.
    pub agent_id: String,
    /// When the writer last changed something, in milliseconds since 1970.
    pub last_change_at: u64,
}

/// A note for an agent, left when a person hands control back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The agent id allowed to read the note, or `None` for any agent.
    #[serde(deserialize_with = "Option::deserialize")]
    pub for_agent: Option<String>,
    /// The private note text.
    pub text: Private,
}

/// The kind of agent call being checked against the lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallKind {
    /// A call that only reads the Space.
    Read,
    /// A call that changes the Space.
    Change,
}

/// The reserved agent id a person's run uses while holding the writer pen.
pub const PERSON_AGENT_ID: &str = "pasokon:person";

/// Who makes a call through the daemon gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    /// An agent identified by its reference.
    Agent(AgentRef),
    /// A person through an operator route.
    Person,
}
