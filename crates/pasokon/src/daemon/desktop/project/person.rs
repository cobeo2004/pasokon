//! Person project operations: jobs through the gate, and the direct server stop.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{Binding, CoreError, Power, SpaceId};

use super::busy;
use super::entry;
use super::errors;
use super::run::{Accept, JobEnv};
use super::server;
use super::workspace;
use crate::daemon::Hub;
use crate::daemon::desktop::Connections;
use crate::daemon::desktop::connection::Connection;
use crate::daemon::hub::{
    ServerView, daemon_not_running_error, space_busy_error, space_not_found_error,
    space_not_running_error,
};

/// Runs a person's sync job, telling `accept` whether it was let in or refused.
pub(crate) async fn person_sync(
    hub: &Arc<Hub>,
    connections: &Arc<Connections>,
    id: SpaceId,
    binding: Binding,
    accept: Accept,
) {
    let refused = accept.clone();
    let result = sync_inner(hub, connections, id, binding, accept).await;
    if let Err(error) = &result {
        refused.refuse(error);
    }
}

async fn sync_inner(
    hub: &Arc<Hub>,
    connections: &Arc<Connections>,
    id: SpaceId,
    binding: Binding,
    accept: Accept,
) -> Result<(), CoreError> {
    let epoch = lease_epoch(hub, id)?;
    let resolved = workspace::from_binding(binding).await?;
    let limits = hub.lock().limits;
    let busy = busy::acquire(id)?;
    let env = JobEnv::person(hub, connections, id, epoch, accept);
    entry::run_sync(env, resolved, true, busy, limits)
        .await
        .map(|_| ())
}

/// Runs a person's setup job.
pub(crate) async fn person_setup(
    hub: &Arc<Hub>,
    connections: &Arc<Connections>,
    id: SpaceId,
    binding: Binding,
    accept: Accept,
) {
    let refused = accept.clone();
    let result = setup_inner(hub, connections, id, binding, accept).await;
    if let Err(error) = &result {
        refused.refuse(error);
    }
}

async fn setup_inner(
    hub: &Arc<Hub>,
    connections: &Arc<Connections>,
    id: SpaceId,
    binding: Binding,
    accept: Accept,
) -> Result<(), CoreError> {
    let epoch = lease_epoch(hub, id)?;
    let resolved = workspace::from_binding(binding).await?;
    let limits = hub.lock().limits;
    let busy = busy::acquire(id)?;
    let env = JobEnv::person(hub, connections, id, epoch, accept);
    entry::run_setup(env, resolved, busy, limits)
        .await
        .map(|_| ())
}

/// Runs a person's start job.
pub(crate) async fn person_start(
    hub: &Arc<Hub>,
    connections: &Arc<Connections>,
    id: SpaceId,
    binding: Binding,
    accept: Accept,
) {
    let refused = accept.clone();
    let result = start_inner(hub, connections, id, binding, accept).await;
    if let Err(error) = &result {
        refused.refuse(error);
    }
}

async fn start_inner(
    hub: &Arc<Hub>,
    connections: &Arc<Connections>,
    id: SpaceId,
    binding: Binding,
    accept: Accept,
) -> Result<(), CoreError> {
    let epoch = lease_epoch(hub, id)?;
    let resolved = workspace::from_binding(binding).await?;
    let limits = hub.lock().limits;
    let busy = busy::acquire(id)?;
    let env = JobEnv::person(hub, connections, id, epoch, accept);
    entry::run_start(env, resolved, busy, limits)
        .await
        .map(|_| ())
}

fn lease_epoch(hub: &Hub, id: SpaceId) -> Result<u64, CoreError> {
    hub.lease_now(id)
        .map(|(_, epoch)| epoch)
        .ok_or_else(space_not_found_error)
}

/// Stops the dev server directly, even while a person has control.
pub(crate) async fn person_stop(
    hub: &Arc<Hub>,
    connections: &Arc<Connections>,
    id: SpaceId,
) -> Result<(), CoreError> {
    {
        let inner = hub.lock();
        if inner.closing {
            return Err(daemon_not_running_error());
        }
        if !inner.state.spaces.contains_key(&id) {
            return Err(space_not_found_error());
        }
        if inner.ops.contains_key(&id) {
            return Err(space_busy_error());
        }
        let running = inner
            .runtime
            .get(&id)
            .is_some_and(|runtime| runtime.runtime.power == Power::Running);
        if !running {
            return Err(space_not_running_error());
        }
    }
    let busy = busy::acquire(id)?;
    let connection = connections.acquire(id).await?;
    let stopped = stop_within(&connection).await?;
    let (_, url) = hub.project_manifest_live(id);
    if stopped {
        let serial = hub.project_raise_serial(id);
        hub.project_set_server(
            id,
            Some(ServerView {
                running: false,
                url,
            }),
            serial,
        );
    } else {
        let serial = hub.project_job_serial(id);
        hub.project_set_server(id, None, serial);
    }
    drop(busy);
    Ok(())
}

async fn stop_within(connection: &Connection) -> Result<bool, CoreError> {
    match tokio::time::timeout(Duration::from_secs(10), server::stop(connection)).await {
        Ok(result) => result,
        Err(_) => Err(errors::timeout_error()),
    }
}
