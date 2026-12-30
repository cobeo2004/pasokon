//! The takeover lease: who controls a Space, requests, the writer pen and notes.

use crate::error::{CoreError, ErrorCode};
use crate::private::Private;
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

/// The control state of one Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    owner: Owner,
    epoch: u64,
    since: u64,
    request: Option<Request>,
    last_agent: Option<Seen>,
    writer: Option<Writer>,
    note: Option<Note>,
    #[serde(skip)]
    running_changes: u32,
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

    fn set_owner(&mut self, owner: Owner, now: u64) {
        self.owner = owner;
        self.epoch = self.epoch.saturating_add(1);
        self.since = now;
        self.writer = None;
        self.running_changes = 0;
    }

    /// Lets a person take control, returning whether control changed.
    pub fn take(&mut self, now: u64) -> bool {
        match self.owner {
            Owner::Agent | Owner::AgentRequestedHuman => {
                self.set_owner(Owner::Human, now);
                self.note = None;
                true
            }
            Owner::Human => false,
        }
    }

    /// Asks a person to take control and returns the new epoch.
    pub fn request_human(
        &mut self,
        agent: AgentRef,
        reason: Private,
        timeout_ms: u64,
        now: u64,
    ) -> Result<u64, CoreError> {
        let text = reason.expose();
        if text.trim().is_empty() || text.chars().count() > MAX_REASON_CHARS {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "Reason must be between 1 and 500 characters.",
            ));
        }
        if !(MIN_TAKEOVER_MS..=MAX_TAKEOVER_MS).contains(&timeout_ms) {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "Takeover timeout must be between 1000 and 3600000 milliseconds.",
            ));
        }
        match self.owner {
            Owner::Agent => {
                self.set_owner(Owner::AgentRequestedHuman, now);
                self.request = Some(Request {
                    agent,
                    reason,
                    requested_at: now,
                    expires_at: now.saturating_add(timeout_ms),
                    waiting: true,
                });
                Ok(self.epoch)
            }
            Owner::AgentRequestedHuman => {
                let same_agent = self
                    .request
                    .as_ref()
                    .is_some_and(|request| request.agent.id == agent.id);
                if same_agent {
                    Ok(self.epoch)
                } else {
                    Err(CoreError::new(
                        ErrorCode::HumanInControl,
                        "Human is in control.",
                    ))
                }
            }
            Owner::Human => Err(CoreError::new(
                ErrorCode::HumanInControl,
                "Human is in control.",
            )),
        }
    }

    /// Expires a waiting request at the given time and returns its agent.
    pub fn expire(&mut self, now: u64) -> Option<AgentRef> {
        if self.owner == Owner::Agent {
            return None;
        }
        let due = self
            .request
            .as_ref()
            .is_some_and(|request| request.waiting && now >= request.expires_at);
        if !due {
            return None;
        }
        let agent = self.request.as_ref().map(|request| request.agent.clone());
        if let Some(request) = self.request.as_mut() {
            request.waiting = false;
        }
        if self.owner == Owner::AgentRequestedHuman {
            self.set_owner(Owner::Human, now);
        }
        agent
    }

    /// Hands control back to an agent when the epoch matches.
    pub fn hand_back(
        &mut self,
        epoch: u64,
        note: Option<Private>,
        now: u64,
    ) -> Result<Option<Request>, CoreError> {
        if note
            .as_ref()
            .is_some_and(|text| text.expose().chars().count() > MAX_NOTE_CHARS)
        {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "Note must be at most 2000 characters.",
            ));
        }
        if self.owner == Owner::Agent || self.epoch != epoch {
            return Err(CoreError::new(
                ErrorCode::StaleLease,
                "The lease has changed.",
            ));
        }
        let returned = self.request.take();
        let for_agent = returned.as_ref().map(|request| request.agent.id.clone());
        let stored = note.and_then(|text| {
            if text.expose().trim().is_empty() {
                None
            } else {
                Some(Note { for_agent, text })
            }
        });
        self.note = stored;
        self.set_owner(Owner::Agent, now);
        Ok(returned)
    }

    /// Checks an agent call against the lease and records it when allowed.
    pub fn check_call(
        &mut self,
        agent: AgentRef,
        kind: CallKind,
        now: u64,
    ) -> Result<(), CoreError> {
        if self.owner != Owner::Agent {
            return Err(CoreError::new(
                ErrorCode::HumanInControl,
                "Human is in control.",
            ));
        }
        if kind == CallKind::Change {
            let busy = self.writer.as_ref().is_some_and(|writer| {
                writer.agent_id != agent.id
                    && (self.running_changes > 0
                        || now < writer.last_change_at.saturating_add(WRITER_HOLD_MS))
            });
            if busy {
                return Err(CoreError::new(
                    ErrorCode::SpaceBusy,
                    "Another agent is changing the space.",
                ));
            }
        }
        let agent_id = agent.id.clone();
        self.last_agent = Some(Seen { agent, at: now });
        if kind == CallKind::Change {
            self.writer = Some(Writer {
                agent_id,
                last_change_at: now,
            });
            self.running_changes = self.running_changes.saturating_add(1);
        }
        Ok(())
    }

    /// Ends one running change if its agent, epoch and writer still match.
    pub fn end_change(&mut self, agent_id: &str, epoch: u64, now: u64) {
        let matches = self.epoch == epoch
            && self.running_changes > 0
            && self
                .writer
                .as_ref()
                .is_some_and(|writer| writer.agent_id == agent_id);
        if matches {
            self.running_changes = self.running_changes.saturating_sub(1);
            if let Some(writer) = self.writer.as_mut() {
                writer.last_change_at = now;
            }
        }
    }

    /// Checks that input is allowed for the current human lease epoch.
    pub fn check_input(&self, epoch: u64) -> Result<(), CoreError> {
        if self.owner == Owner::Human && self.epoch == epoch {
            Ok(())
        } else {
            Err(CoreError::new(
                ErrorCode::StaleLease,
                "The lease has changed.",
            ))
        }
    }

    /// Takes the pending note when it belongs to this agent.
    pub fn take_note(&mut self, agent_id: &str) -> Option<Private> {
        if self.owner != Owner::Agent {
            return None;
        }
        let deliver = match self.note.as_ref() {
            Some(note) => match &note.for_agent {
                Some(target) => target == agent_id,
                None => true,
            },
            None => false,
        };
        if deliver {
            self.note.take().map(|note| note.text)
        } else {
            None
        }
    }
}
