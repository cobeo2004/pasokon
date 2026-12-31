//! Admitting a person's input without waking long polls, and releasing it.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, Owner, Power, Private, Request, SpaceId};

use super::state::Hub;
use super::types::space_not_running_error;
use crate::daemon::desktop::Connections;
use crate::daemon::desktop::connection::Connection;
use crate::daemon::desktop::input::held::lift_all;
use crate::daemon::desktop::person::allowed::Refused;
use crate::daemon::desktop::person::events::{InputBody, join_moves};
use crate::daemon::desktop::person::hands::{PersonHands, send_event};

const RELEASE_LIMIT: Duration = Duration::from_secs(1);

impl Hub {
    /// Returns the lease epoch when a person holds control of the Space.
    pub fn person_epoch(&self, id: SpaceId) -> Result<u64, CoreError> {
        let inner = self.lock();
        let Some(record) = inner.state.spaces.get(&id) else {
            return Err(space_not_running_error());
        };
        let epoch = record.lease.epoch();
        record.lease.check_input(epoch)?;
        Ok(epoch)
    }

    /// Checks the person still holds the lease and the Space is running.
    pub fn person_input(&self, id: SpaceId, epoch: u64) -> Result<(), CoreError> {
        let now = self.now();
        let mut inner = self.lock();
        let Some(record) = inner.state.spaces.get(&id) else {
            return Err(space_not_running_error());
        };
        record.lease.check_input(epoch)?;
        let running = !inner.closing
            && !inner.ops.contains_key(&id)
            && inner
                .runtime
                .get(&id)
                .is_some_and(|runtime| runtime.runtime.power == Power::Running);
        if !running {
            return Err(space_not_running_error());
        }
        if let Some(record) = inner.state.spaces.get_mut(&id) {
            record.last_active_at = now;
        }
        inner.dirty = true;
        Ok(())
    }

    pub(crate) fn lease_matches_human(&self, id: SpaceId, epoch: u64) -> bool {
        let inner = self.lock();
        inner.state.spaces.get(&id).is_some_and(|record| {
            record.lease.owner() == Owner::Human && record.lease.epoch() == epoch
        })
    }

    /// Returns the lease owner and epoch of a Space, if it exists.
    pub(crate) fn lease_now(&self, id: SpaceId) -> Option<(Owner, u64)> {
        let inner = self.lock();
        inner
            .state
            .spaces
            .get(&id)
            .map(|record| (record.lease.owner(), record.lease.epoch()))
    }

    pub(crate) fn human_owns(&self, id: SpaceId) -> bool {
        let inner = self.lock();
        inner
            .state
            .spaces
            .get(&id)
            .is_some_and(|record| record.lease.owner() == Owner::Human)
    }
}

/// Sends the batch one event at a time under the person lock, while `live` says
/// its viewer is still the open one.
pub(crate) async fn process_input(
    connections: &Arc<Connections>,
    hub: &Hub,
    space: SpaceId,
    body: InputBody,
    live: impl Fn() -> bool + Send + Sync,
) -> Result<(), Refused> {
    let allowed = || {
        if !live() {
            return Err(Refused::ViewerGone);
        }
        hub.person_input(space, body.epoch).map_err(Refused::Core)
    };
    let connection = connections.acquire(space).await?;
    let person_lock = connections.person(space);
    let initial_buttons = {
        let person = person_lock.lock().await;
        person.buttons.clone()
    };
    let events = join_moves(body.events, &initial_buttons);
    if events.is_empty() {
        let _person = person_lock.lock().await;
        return allowed();
    }
    for event in events {
        let mut person = person_lock.clone().lock_owned().await;
        allowed()?;
        let sent = async {
            prepare(&mut person, &connection, body.epoch).await?;
            allowed()?;
            send_event(&mut person, &connection, &allowed, event).await
        }
        .await;
        if !live() {
            // The viewer's own release may have given up waiting for this lock.
            if hub.human_owns(space) {
                let deadline = tokio::time::Instant::now() + RELEASE_LIMIT;
                lift_before(&mut person, &connection, deadline).await;
            }
            return Err(Refused::ViewerGone);
        }
        sent?;
    }
    Ok(())
}

/// Lifts everything by the deadline, or leaves it to the next input or agent call.
async fn lift_before(
    person: &mut PersonHands,
    connection: &Connection,
    deadline: tokio::time::Instant,
) {
    let held = connection.connections().held();
    match tokio::time::timeout_at(deadline, lift_all(connection, held, &[])).await {
        Ok(Ok(())) => person.clear_held(),
        _ => {
            person.epoch = None;
            connection.require_reset();
        }
    }
}

async fn prepare(
    person: &mut PersonHands,
    connection: &Connection,
    epoch: u64,
) -> Result<(), CoreError> {
    let connections = connection.connections();
    let space = connection.space_id();
    if person.epoch == Some(epoch) {
        if person.owed
            && let Some(_turn) = connections.try_turn(space)
        {
            let except = person.except();
            lift_all(connection, connections.held(), &except).await?;
            person.owed = false;
        }
        return Ok(());
    }
    person.clear_held();
    person.screen = None;
    let turn = connections.try_turn(space);
    let busy = turn.is_none();
    lift_all(connection, connections.held(), &[]).await?;
    drop(turn);
    person.epoch = Some(epoch);
    person.owed = busy;
    Ok(())
}

/// Releases what the person holds when their viewer ends.
pub(crate) async fn release_on_viewer_end(hub: &Hub, connection: &Connection) {
    let connections = connection.connections();
    let space = connection.space_id();
    let lock = connections.person(space);
    let deadline = tokio::time::Instant::now() + RELEASE_LIMIT;
    match tokio::time::timeout_at(deadline, lock.lock_owned()).await {
        Ok(mut person) => {
            if !hub.human_owns(space) {
                return;
            }
            lift_before(&mut person, connection, deadline).await;
        }
        Err(_) => {
            if hub.human_owns(space) {
                connections.require_reset(space);
            }
        }
    }
}

/// Releases the person's input and hands back while still holding the person lock.
pub(crate) async fn release_and_hand_back(
    hub: &Hub,
    connections: &Arc<Connections>,
    space: SpaceId,
    epoch: u64,
    note: Option<Private>,
) -> Result<Option<Request>, CoreError> {
    let owner = match hub.lease_now(space) {
        Some((owner, now)) if now == epoch && owner != Owner::Agent => owner,
        _ => return hub.hand_back(space, epoch, note),
    };
    let viewers = connections.external();
    let bar = viewers.close(space).await;
    if owner == Owner::AgentRequestedHuman {
        // A declined request: nobody took control, so nothing is held.
        let result = hub.hand_back(space, epoch, note);
        drop(bar);
        return result;
    }
    let lock = connections.person(space);
    let deadline = tokio::time::Instant::now() + RELEASE_LIMIT;
    let result = match tokio::time::timeout_at(deadline, lock.lock_owned()).await {
        Ok(mut person) => {
            if hub.lease_matches_human(space, epoch) {
                match connections.cached_connection(space) {
                    Some(connection) => lift_before(&mut person, &connection, deadline).await,
                    None => connections.require_reset(space),
                }
            }
            let result = hub.hand_back(space, epoch, note);
            drop(person);
            result
        }
        Err(_) => {
            connections.require_reset(space);
            hub.hand_back(space, epoch, note)
        }
    };
    drop(bar);
    result
}
