//! Asking a person to take control and checking on the request.

use std::time::Duration;

use pasokon_core::{AgentRef, CoreError, Owner, Power, Private, SpaceId};

use crate::daemon::gate::cancel_calls_locked;

use super::state::{Hub, ensure_open};
use super::types::{
    TakeoverAnswer, TakeoverState, human_in_control_error, space_not_found_error,
    space_not_running_error,
};

const MAX_STATUS_WAIT_MS: u64 = 45_000;

enum Evaluation {
    Return(TakeoverState),
    Wait { expires_at: u64 },
}

impl Hub {
    /// Reports whether a note is waiting for this agent without taking it.
    pub fn note_waiting(&self, id: SpaceId, agent_id: &str) -> bool {
        let inner = self.lock();
        inner
            .state
            .spaces
            .get(&id)
            .is_some_and(|record| record.lease.has_note_for(agent_id))
    }

    /// Asks a person to take control and cancels every running call on the Space.
    pub fn request_human(
        &self,
        id: SpaceId,
        agent: AgentRef,
        reason: Private,
        timeout_ms: u64,
    ) -> Result<u64, CoreError> {
        let now = self.now();
        let mut inner = self.lock();
        ensure_open(&inner)?;
        if !inner.state.spaces.contains_key(&id) {
            return Err(space_not_running_error());
        }
        let power = inner.runtime.get(&id).map(|runtime| runtime.runtime.power);
        if !matches!(power, Some(Power::Running | Power::Paused)) {
            return Err(space_not_running_error());
        }
        let previous = inner.state.clone();
        let epoch = match inner.state.spaces.get_mut(&id) {
            Some(record) => record.lease.request_human(agent, reason, timeout_ms, now)?,
            None => return Err(space_not_found_error()),
        };
        if inner.state != previous {
            self.commit(&mut inner, previous)?;
        }
        cancel_calls_locked(&mut inner, id, &human_in_control_error());
        drop(inner);
        self.bump();
        Ok(epoch)
    }

    /// Waits at most 45 seconds for a takeover request to change.
    pub async fn takeover_status(
        &self,
        id: SpaceId,
        agent_id: &str,
        wait_ms: u64,
    ) -> Result<TakeoverAnswer, CoreError> {
        let wait = Duration::from_millis(wait_ms.min(MAX_STATUS_WAIT_MS));
        let deadline = tokio::time::Instant::now() + wait;
        let mut receiver = self.changes.subscribe();
        let mut asked_while_human = None;
        let mut beginning_epoch = None;
        loop {
            let _ = *receiver.borrow_and_update();
            let now = self.now();
            let (evaluation, epoch) = self.evaluate_takeover(id, agent_id, now)?;
            let beginning = *beginning_epoch.get_or_insert(epoch);
            if epoch != beginning {
                let state = match evaluation {
                    Evaluation::Return(state) => state,
                    Evaluation::Wait { expires_at } => TakeoverState::Waiting { expires_at },
                };
                return Ok(TakeoverAnswer { state, epoch });
            }
            match evaluation {
                Evaluation::Return(state) => {
                    let working = state == TakeoverState::HumanInControl { timed_out: false };
                    if !*asked_while_human.get_or_insert(working)
                        || !working
                        || tokio::time::Instant::now() >= deadline
                    {
                        return Ok(TakeoverAnswer { state, epoch });
                    }
                    tokio::select! {
                        changed = receiver.changed() => {
                            if changed.is_err() {
                                return Ok(TakeoverAnswer { state, epoch });
                            }
                        }
                        _ = tokio::time::sleep_until(deadline) => {}
                    }
                }
                Evaluation::Wait { expires_at } => {
                    asked_while_human = Some(false);
                    if tokio::time::Instant::now() >= deadline {
                        return Ok(TakeoverAnswer {
                            state: TakeoverState::Waiting { expires_at },
                            epoch,
                        });
                    }
                    tokio::select! {
                        changed = receiver.changed() => {
                            if changed.is_err() {
                                return Ok(TakeoverAnswer {
                                    state: TakeoverState::Waiting { expires_at },
                                    epoch,
                                });
                            }
                        }
                        _ = tokio::time::sleep_until(deadline) => {}
                    }
                }
            }
        }
    }

    fn evaluate_takeover(
        &self,
        id: SpaceId,
        agent_id: &str,
        now: u64,
    ) -> Result<(Evaluation, u64), CoreError> {
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let (owner, epoch) = match inner.state.spaces.get(&id) {
            Some(record) => (record.lease.owner(), record.lease.epoch()),
            None => return Err(space_not_found_error()),
        };
        let request = inner.state.spaces.get(&id).and_then(|record| {
            record
                .lease
                .request()
                .map(|request| (request.waiting, request.expires_at))
        });
        match owner {
            Owner::Agent => {
                let previous = inner.state.clone();
                let notes = match inner.state.spaces.get_mut(&id) {
                    Some(record) => record.lease.take_notes(agent_id),
                    None => return Err(space_not_found_error()),
                };
                if !notes.is_empty() {
                    self.commit(&mut inner, previous)?;
                    drop(inner);
                    self.bump();
                }
                Ok((
                    Evaluation::Return(TakeoverState::AgentInControl { notes }),
                    epoch,
                ))
            }
            Owner::AgentRequestedHuman => {
                let mut waiting = false;
                let mut expires_at = 0;
                if let Some((is_waiting, at)) = request {
                    waiting = is_waiting;
                    expires_at = at;
                }
                if waiting && now < expires_at {
                    return Ok((Evaluation::Wait { expires_at }, epoch));
                }
                if waiting {
                    let previous = inner.state.clone();
                    if let Some(record) = inner.state.spaces.get_mut(&id) {
                        let _expired = record.lease.expire(now);
                    }
                    let owner_changed =
                        inner.state.spaces.get(&id).is_some_and(|record| {
                            record.lease.owner() != Owner::AgentRequestedHuman
                        });
                    if owner_changed {
                        cancel_calls_locked(&mut inner, id, &human_in_control_error());
                    }
                    self.commit(&mut inner, previous)?;
                    let epoch = inner
                        .state
                        .spaces
                        .get(&id)
                        .map_or(epoch, |record| record.lease.epoch());
                    drop(inner);
                    self.bump();
                    return Ok((
                        Evaluation::Return(TakeoverState::HumanInControl { timed_out: true }),
                        epoch,
                    ));
                }
                Ok((
                    Evaluation::Return(TakeoverState::HumanInControl { timed_out: true }),
                    epoch,
                ))
            }
            Owner::Human => {
                let mut waiting = false;
                let mut expires_at = 0;
                if let Some((is_waiting, at)) = request {
                    waiting = is_waiting;
                    expires_at = at;
                }
                if waiting && now >= expires_at {
                    let previous = inner.state.clone();
                    if let Some(record) = inner.state.spaces.get_mut(&id) {
                        let _expired = record.lease.expire(now);
                    }
                    self.commit(&mut inner, previous)?;
                    let epoch = inner
                        .state
                        .spaces
                        .get(&id)
                        .map_or(epoch, |record| record.lease.epoch());
                    drop(inner);
                    self.bump();
                    return Ok((
                        Evaluation::Return(TakeoverState::HumanInControl { timed_out: true }),
                        epoch,
                    ));
                }
                let timed_out = request.is_some_and(|(waiting, _)| !waiting);
                Ok((
                    Evaluation::Return(TakeoverState::HumanInControl { timed_out }),
                    epoch,
                ))
            }
        }
    }
}
