//! A person's run in the pen, and the reserved agent id.

use super::{Actor, AgentRef, Lease, Owner, PERSON_AGENT_ID, Writer};
use crate::shared::{CoreError, ErrorCode};

impl Lease {
    /// Starts a person's run in the pen and returns the lease epoch.
    pub fn begin_person_run(&mut self, now: u64) -> Result<u64, CoreError> {
        if self.owner != Owner::Agent {
            return Err(CoreError::new(
                ErrorCode::HumanInControl,
                "Human is in control.",
            ));
        }
        if self.person_run {
            return Err(CoreError::new(
                ErrorCode::SpaceBusy,
                "A person is setting up this computer's project. Try again in a moment.",
            ));
        }
        if self.running_changes > 0 {
            return Err(CoreError::new(
                ErrorCode::SpaceBusy,
                "An agent is working on this computer. Try again in a moment.",
            ));
        }
        self.person_run = true;
        self.writer = Some(Writer {
            agent_id: PERSON_AGENT_ID.to_string(),
            last_change_at: now,
        });
        Ok(self.epoch)
    }

    /// Ends a person's run and gives the pen back at once when epoch and writer match.
    pub fn end_person_run(&mut self, epoch: u64) {
        let matches = self.person_run
            && self.epoch == epoch
            && self
                .writer
                .as_ref()
                .is_some_and(|writer| writer.agent_id == PERSON_AGENT_ID);
        if matches {
            self.person_run = false;
            self.writer = None;
        }
    }

    /// Refuses the reserved person id where an agent id is read.
    pub fn check_agent(agent: &AgentRef) -> Result<(), CoreError> {
        if agent.id == PERSON_AGENT_ID {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "The agent id pasokon:person is reserved.",
            ));
        }
        Ok(())
    }
}

/// Refuses an actor whose agent id is reserved.
pub(crate) fn check_actor(actor: &Actor) -> Result<(), CoreError> {
    match actor {
        Actor::Agent(agent) => Lease::check_agent(agent),
        Actor::Person => Ok(()),
    }
}
