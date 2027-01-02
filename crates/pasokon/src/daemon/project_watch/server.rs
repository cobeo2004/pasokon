//! Watching each running computer's dev server through the desktop client.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use pasokon_core::{SpaceId, SpaceRecord};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::daemon::Hub;
use crate::daemon::desktop::Connections;
use crate::daemon::desktop::project::server;
use crate::daemon::hub::{Inner, ServerView, is_remote};

const LOCAL_INTERVAL: Duration = Duration::from_secs(5);
const REMOTE_INTERVAL: Duration = Duration::from_secs(15);
const FIND_LIMIT: Duration = Duration::from_secs(3);

pub(crate) fn spawn(hub: Arc<Hub>, connections: Arc<Connections>, shutdown: CancellationToken) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval_at(Instant::now(), LOCAL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last: BTreeMap<SpaceId, Instant> = BTreeMap::new();
        let running: Arc<Mutex<BTreeSet<SpaceId>>> = Arc::new(Mutex::new(BTreeSet::new()));
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = interval.tick() => {
                    schedule(&hub, &connections, &shutdown, &mut last, &running);
                }
            }
        }
    });
}

fn lock_running(running: &Arc<Mutex<BTreeSet<SpaceId>>>) -> MutexGuard<'_, BTreeSet<SpaceId>> {
    match running.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn schedule(
    hub: &Arc<Hub>,
    connections: &Arc<Connections>,
    shutdown: &CancellationToken,
    last: &mut BTreeMap<SpaceId, Instant>,
    running: &Arc<Mutex<BTreeSet<SpaceId>>>,
) {
    let now = Instant::now();
    let (candidates, all) = candidates(hub);
    last.retain(|id, _| all.contains(id));
    for (id, remote) in candidates {
        if lock_running(running).contains(&id) {
            continue;
        }
        let interval = if remote {
            REMOTE_INTERVAL
        } else {
            LOCAL_INTERVAL
        };
        if last
            .get(&id)
            .is_some_and(|at| now.duration_since(*at) + Duration::from_millis(100) < interval)
        {
            continue;
        }
        last.insert(id, now);
        lock_running(running).insert(id);
        let serials = hub.project_serials(id);
        let hub = Arc::clone(hub);
        let connections = Arc::clone(connections);
        let running = Arc::clone(running);
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                _ = shutdown.cancelled() => None,
                result = tokio::time::timeout(FIND_LIMIT, check(&connections, id)) => match result {
                    Ok(Ok(state)) => Some(state),
                    _ => None,
                },
            };
            if let Some(state) = result
                && still_watching(&hub, id)
            {
                let (_, url) = hub.project_manifest_live(id);
                let view = state.map(|state| ServerView {
                    running: state.running,
                    url,
                });
                hub.project_watched_server(id, view, serials);
            }
            lock_running(&running).remove(&id);
        });
    }
}

async fn check(
    connections: &Arc<Connections>,
    id: SpaceId,
) -> Result<Option<server::State>, pasokon_core::CoreError> {
    let connection = connections.acquire(id).await?;
    server::find(&connection).await
}

/// Whether the computer has our copy, or a server this service knows of: a copy from before
/// `synced` was saved has none, and a failed commit clears it while the old server still runs.
fn has_project(inner: &Inner, id: SpaceId, record: &SpaceRecord) -> bool {
    record.synced.is_some()
        || inner
            .projects
            .get(&id)
            .is_some_and(|live| live.server.is_some())
}

fn candidates(hub: &Hub) -> (Vec<(SpaceId, bool)>, BTreeSet<SpaceId>) {
    let inner = hub.lock();
    let all: BTreeSet<SpaceId> = inner.state.spaces.keys().copied().collect();
    let mut found = Vec::new();
    for (id, record) in &inner.state.spaces {
        if inner.ops.contains_key(id) || !has_project(&inner, *id, record) {
            continue;
        }
        let running = inner
            .runtime
            .get(id)
            .is_some_and(|runtime| runtime.runtime.power == pasokon_core::Power::Running);
        if !running {
            continue;
        }
        if inner
            .projects
            .get(id)
            .is_some_and(|live| live.job.is_some())
        {
            continue;
        }
        found.push((*id, is_remote(record)));
    }
    (found, all)
}

fn still_watching(hub: &Hub, id: SpaceId) -> bool {
    let inner = hub.lock();
    if inner.closing || inner.ops.contains_key(&id) {
        return false;
    }
    let Some(record) = inner.state.spaces.get(&id) else {
        return false;
    };
    if !has_project(&inner, id, record) {
        return false;
    }
    if inner
        .projects
        .get(&id)
        .is_some_and(|live| live.job.is_some())
    {
        return false;
    }
    inner
        .runtime
        .get(&id)
        .is_some_and(|runtime| runtime.runtime.power == pasokon_core::Power::Running)
}
