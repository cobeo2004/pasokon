//! Human takeover control: take, request, expire, hand back and notes.

use super::{
    AgentRef, Lease, MAX_NOTE_CHARS, MAX_REASON_CHARS, MAX_TAKEOVER_MS, MIN_TAKEOVER_MS, Note,
    Owner, Request,
};
use crate::shared::{CoreError, ErrorCode, Private};

impl Lease {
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
