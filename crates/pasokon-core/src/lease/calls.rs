//! Agent call checks, the writer pen and human input epoch checks.

use super::person::check_actor;
use super::{
    Actor, AgentRef, CallKind, Lease, Owner, PERSON_AGENT_ID, Seen, WRITER_HOLD_MS, Writer,
};
use crate::shared::{CoreError, ErrorCode};

impl Lease {
    /// Checks an agent call, records it when allowed and returns the current epoch.
    pub fn check_call(
        &mut self,
        agent: AgentRef,
        kind: CallKind,
        now: u64,
    ) -> Result<u64, CoreError> {
        check_actor(&Actor::Agent(agent.clone()))?;
        if self.owner != Owner::Agent {
            return Err(CoreError::new(
                ErrorCode::HumanInControl,
                "Human is in control.",
            ));
        }
        if kind == CallKind::Change {
            if self.person_run {
                return Err(CoreError::new(
                    ErrorCode::SpaceBusy,
                    "A person is setting up this computer's project. Try again in a moment.",
                ));
            }
            let busy = self
                .pen_holder_at(now)
                .is_some_and(|holder| holder != agent.id.as_str());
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
            let last_change_at = match &self.writer {
                Some(writer) if writer.agent_id == agent_id => writer.last_change_at.max(now),
                _ => now,
            };
            self.writer = Some(Writer {
                agent_id,
                last_change_at,
            });
            self.running_changes = self.running_changes.saturating_add(1);
        }
        Ok(self.epoch)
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
                writer.last_change_at = writer.last_change_at.max(now);
            }
        }
    }

    /// Returns the agent id holding the writer pen at the given time, if any.
    pub fn pen_holder(&self, now: u64) -> Option<&str> {
        self.pen_holder_at(now)
    }

    fn pen_holder_at(&self, now: u64) -> Option<&str> {
        if self.person_run {
            return None;
        }
        let writer = self.writer.as_ref()?;
        if writer.agent_id == PERSON_AGENT_ID {
            return None;
        }
        if self.running_changes > 0 || now < writer.last_change_at.saturating_add(WRITER_HOLD_MS) {
            Some(writer.agent_id.as_str())
        } else {
            None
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
}
