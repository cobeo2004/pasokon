//! The Lease struct, its getters and the single private owner change.

use super::{Note, Owner, Request, Seen, Writer};
use serde::{Deserialize, Serialize};

/// The control state of one Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub(super) owner: Owner,
    pub(super) epoch: u64,
    pub(super) since: u64,
    pub(super) request: Option<Request>,
    pub(super) last_agent: Option<Seen>,
    pub(super) writer: Option<Writer>,
    pub(super) note: Option<Note>,
    #[serde(skip)]
    pub(super) running_changes: u32,
}

impl Lease {
    /// Creates a lease owned by an agent at epoch 1 and the given time.
    pub fn new(now: u64) -> Self {
        Self {
            owner: Owner::Agent,
            epoch: 1,
            since: now,
            request: None,
            last_agent: None,
            writer: None,
            note: None,
            running_changes: 0,
        }
    }

    /// Returns the current owner.
    pub fn owner(&self) -> Owner {
        self.owner
    }

    /// Returns the current epoch.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Returns when the current owner took control, in milliseconds since 1970.
    pub fn since(&self) -> u64 {
        self.since
    }

    /// Returns the pending request for a person, if any.
    pub fn request(&self) -> Option<&Request> {
        self.request.as_ref()
    }

    /// Returns the last agent call seen, if any.
    pub fn last_agent(&self) -> Option<&Seen> {
        self.last_agent.as_ref()
    }

    /// Returns the agent holding the writer pen, if any.
    pub fn writer(&self) -> Option<&Writer> {
        self.writer.as_ref()
    }

    /// Returns the pending note for an agent, if any.
    pub fn note(&self) -> Option<&Note> {
        self.note.as_ref()
    }

    /// Returns how many changes are currently running.
    pub fn running_changes(&self) -> u32 {
        self.running_changes
    }

    pub(super) fn set_owner(&mut self, owner: Owner, now: u64) {
        self.owner = owner;
        self.epoch = self.epoch.saturating_add(1);
        self.since = now;
        self.writer = None;
        self.running_changes = 0;
    }
}
