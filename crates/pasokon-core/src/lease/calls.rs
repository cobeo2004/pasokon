//! Agent call checks, the writer pen and human input epoch checks.

use super::{AgentRef, CallKind, Lease, Owner, Seen, WRITER_HOLD_MS, Writer};
use crate::shared::{CoreError, ErrorCode};

impl Lease {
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
}
