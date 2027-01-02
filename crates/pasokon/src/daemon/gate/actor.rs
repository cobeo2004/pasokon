//! Actor checks and admission helpers for the call gate.

use pasokon_core::{Actor, CallKind, CoreError, Lease, SpaceRecord};

/// Refuses a reserved agent id before any gate work.
pub(crate) fn validate(actor: &Actor) -> Result<(), CoreError> {
    if let Actor::Agent(agent) = actor {
        Lease::check_agent(agent)?;
    }
    Ok(())
}

/// Admits a running Space's call as an agent or begins a person's run in the pen.
pub(crate) fn begin(
    record: &mut SpaceRecord,
    actor: &Actor,
    kind: CallKind,
    now: u64,
) -> Result<u64, CoreError> {
    match actor {
        Actor::Agent(agent) => record.lease.check_call(agent.clone(), kind, now),
        Actor::Person => record.lease.begin_person_run(now),
    }
}
