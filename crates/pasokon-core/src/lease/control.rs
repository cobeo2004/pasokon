//! Human takeover control: take, request, expire, hand back and notes.

use super::{
    AgentRef, Lease, MAX_NOTE_CHARS, MAX_REASON_CHARS, MAX_TAKEOVER_MS, MIN_TAKEOVER_MS, Note,
    Owner, Request,
};
use crate::shared::{CoreError, ErrorCode, Private};

const MAX_NOTES: usize = 8;

impl Lease {
    /// Lets a person take control, returning whether control changed.
    /// Cancel running changes on every owner change; read `running_changes` before the call, because it resets to 0.
    pub fn take(&mut self, now: u64) -> bool {
        match self.owner {
            Owner::Agent | Owner::AgentRequestedHuman => {
                self.set_owner(Owner::Human, now);
                true
            }
            Owner::Human => false,
        }
    }

    /// Asks a person to take control and returns the new epoch.
    /// Cancel running changes on every owner change; read `running_changes` before the call, because it resets to 0.
    pub fn request_human(
        &mut self,
        agent: AgentRef,
        reason: Private,
        timeout_ms: u64,
        now: u64,
    ) -> Result<u64, CoreError> {
        Self::check_agent(&agent)?;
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
    /// Cancel running changes on every owner change; read `running_changes` before the call, because it resets to 0.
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
    /// Cancel running changes on every owner change; read `running_changes` before the call, because it resets to 0.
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
        if let Some(text) = note
            && !text.expose().trim().is_empty()
        {
            self.store_note(for_agent, text);
        }
        self.set_owner(Owner::Agent, now);
        Ok(returned)
    }

    /// Takes the notes for this agent and for any agent, oldest first.
    pub fn take_notes(&mut self, agent_id: &str) -> Vec<Private> {
        if self.owner != Owner::Agent {
            return Vec::new();
        }
        let mut delivered = Vec::new();
        let mut kept = Vec::new();
        for note in std::mem::take(&mut self.notes) {
            if note_is_for(&note, agent_id) {
                delivered.push(note.text);
            } else {
                kept.push(note);
            }
        }
        self.notes = kept;
        delivered
    }

    /// Reports whether a note is waiting for this agent while an agent has control.
    pub fn has_note_for(&self, agent_id: &str) -> bool {
        self.owner == Owner::Agent && self.notes.iter().any(|note| note_is_for(note, agent_id))
    }

    fn store_note(&mut self, for_agent: Option<String>, text: Private) {
        self.notes
            .retain(|note| note.for_agent.as_deref() != for_agent.as_deref());
        self.notes.push(Note { for_agent, text });
        let excess = self.notes.len().saturating_sub(MAX_NOTES);
        if excess > 0 {
            self.notes.drain(..excess);
        }
    }
}

fn note_is_for(note: &Note, agent_id: &str) -> bool {
    match &note.for_agent {
        Some(target) => target == agent_id,
        None => true,
    }
}
