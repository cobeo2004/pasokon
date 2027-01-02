//! Watching each computer's `.pasokon.json` on this Mac.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use pasokon_core::{ReadyUrl, SpaceId};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::daemon::Hub;
use crate::daemon::desktop::project::manifest_file::{self, WatchKey, WatchValue};
use crate::daemon::hub::ManifestView;

const ROUND_MS: u64 = 5_000;
const INTERVAL: Duration = Duration::from_secs(2);

struct WatchEntry {
    root: String,
    key: WatchKey,
}

impl fmt::Debug for WatchEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WatchEntry")
            .field("root", &"[private]")
            .field("key", &self.key)
            .finish()
    }
}

pub(crate) fn spawn(hub: Arc<Hub>, shutdown: CancellationToken) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval_at(tokio::time::Instant::now(), INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut cache: BTreeMap<SpaceId, WatchEntry> = BTreeMap::new();
        let in_flight: Arc<Mutex<BTreeSet<SpaceId>>> = Arc::new(Mutex::new(BTreeSet::new()));
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = interval.tick() => {
                    round(&hub, &mut cache, &in_flight, &shutdown).await;
                }
            }
        }
    });
}

fn lock_in_flight(in_flight: &Arc<Mutex<BTreeSet<SpaceId>>>) -> MutexGuard<'_, BTreeSet<SpaceId>> {
    match in_flight.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

async fn round(
    hub: &Arc<Hub>,
    cache: &mut BTreeMap<SpaceId, WatchEntry>,
    in_flight: &Arc<Mutex<BTreeSet<SpaceId>>>,
    shutdown: &CancellationToken,
) {
    let spaces = collect_spaces(hub);
    cache.retain(|id, _| spaces.iter().any(|(space, _)| space == id));
    let mut checks = Vec::new();
    for (id, root) in spaces {
        match root {
            None => {
                cache.remove(&id);
                hub.project_update_manifest(id, None, None);
            }
            Some(root) => {
                if lock_in_flight(in_flight).contains(&id) {
                    continue;
                }
                let previous = cache
                    .get(&id)
                    .filter(|entry| entry.root == root)
                    // Without a view, after a reset or a folder that was away, look afresh.
                    .filter(|_| hub.project_manifest_live(id).0.is_some())
                    .map(|entry| entry.key);
                lock_in_flight(in_flight).insert(id);
                checks.push((id, root, previous));
            }
        }
    }
    if checks.is_empty() {
        return;
    }
    let count = checks.len();
    let (sender, mut receiver) = mpsc::channel(count);
    for (id, root, previous) in checks {
        let sender = sender.clone();
        let in_flight = Arc::clone(in_flight);
        tokio::spawn(async move {
            let root_for_open = root.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                manifest_file::watch_blocking(Path::new(&root_for_open), previous)
            })
            .await;
            lock_in_flight(&in_flight).remove(&id);
            if let Ok((key, value)) = outcome {
                let _ = sender.send((id, root, key, value)).await;
            }
        });
    }
    drop(sender);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(ROUND_MS);
    let mut remaining = count;
    while remaining > 0 {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            break;
        }
        let next = tokio::select! {
            _ = shutdown.cancelled() => break,
            next = tokio::time::timeout(left, receiver.recv()) => next,
        };
        match next {
            Ok(Some((id, root, key, value))) => {
                remaining -= 1;
                cache.insert(id, WatchEntry { root, key });
                apply(hub, id, value);
            }
            _ => break,
        }
    }
}

fn collect_spaces(hub: &Hub) -> Vec<(SpaceId, Option<String>)> {
    let inner = hub.lock();
    inner
        .state
        .spaces
        .iter()
        .map(|(id, record)| {
            let root = record
                .binding
                .as_ref()
                .map(|binding| binding.path.clone())
                .or_else(|| {
                    record
                        .synced
                        .as_ref()
                        .map(|synced| synced.workspace.path.clone())
                });
            (*id, root)
        })
        .collect()
}

fn apply(hub: &Arc<Hub>, id: SpaceId, value: WatchValue) {
    match value {
        WatchValue::Unchanged => {}
        WatchValue::Missing => {
            hub.project_update_manifest(id, Some(ManifestView::None), None);
        }
        WatchValue::Unreadable => {
            hub.project_update_manifest(
                id,
                Some(ManifestView::Invalid(vec![
                    manifest_file::UNREADABLE.to_string(),
                ])),
                None,
            );
        }
        WatchValue::Invalid(details) => {
            hub.project_update_manifest(id, Some(ManifestView::Invalid(details)), None);
        }
        WatchValue::Ok(manifest) => {
            let preview_port = manifest.preview_port.map(u32::from);
            let start = manifest.start.is_some();
            let ready_url = manifest.ready_url.as_ref().map(ReadyUrl::text);
            hub.project_update_manifest(
                id,
                Some(ManifestView::Ok {
                    preview_port,
                    start,
                }),
                ready_url,
            );
        }
    }
}
