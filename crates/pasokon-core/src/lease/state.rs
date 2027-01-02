//! The Lease struct, its getters and the single private owner change.

use super::{Note, Owner, Request, Seen, Writer};
use serde::{Deserialize, Serialize};

/// The control state of one Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub(super) owner: Owner,
    pub(super) epoch: u64,
    pub(super) since: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(super) request: Option<Request>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(super) last_agent: Option<Seen>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(super) writer: Option<Writer>,
    pub(super) notes: Vec<Note>,
    #[serde(skip)]
    pub(super) running_changes: u32,
    #[serde(skip)]
    pub(super) person_run: bool,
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
            notes: Vec::new(),
            running_changes: 0,
            person_run: false,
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

    /// Returns the unread notes, oldest first.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Returns how many changes are currently running, counting a person's run.
    pub fn running_changes(&self) -> u32 {
        self.running_changes
            .saturating_add(u32::from(self.person_run))
    }

    pub(super) fn set_owner(&mut self, owner: Owner, now: u64) {
        self.owner = owner;
        self.epoch = self.epoch.saturating_add(1);
        self.since = now;
        self.writer = None;
        self.running_changes = 0;
        self.person_run = false;
    }
}
