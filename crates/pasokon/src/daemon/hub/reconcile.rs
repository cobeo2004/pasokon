//! Opening the hub and reconciling saved Spaces with live runtimes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use pasokon_core::{CoreError, Limits, Runtime, SpaceId, StartGate, reconcile};
use tokio::sync::{Mutex as TokioMutex, watch};

use crate::backend::{SpaceBackend, SpaceRuntime};
use crate::daemon::clock::Clock;
use crate::daemon::store::Store;

use super::state::{Hub, Inner};

impl Hub {
    /// Loads saved state, reconciles it with the backend and returns the hub.
    pub async fn open(
        backend: Arc<dyn SpaceBackend>,
        store: Store,
        limits: Limits,
        clock: Arc<dyn Clock>,
    ) -> Result<Arc<Self>, CoreError> {
        let loaded = store.load()?;
        let now = clock.now();
        let (changes, _receiver) = watch::channel(0u64);
        let hub = Arc::new(Self {
            backend,
            store,
            clock,
            inner: Mutex::new(Inner {
                state: loaded.state,
                limits,
                runtime: BTreeMap::new(),
                orphans: Vec::new(),
                orphan_ops: std::collections::BTreeSet::new(),
                ops: BTreeMap::new(),
                op_versions: BTreeMap::new(),
                failures: BTreeMap::new(),
                calls: BTreeMap::new(),
                next_call_id: 0,
                cancelled_creates: std::collections::BTreeSet::new(),
                backend_error: None,
                state_set_aside: loaded.set_aside.is_some(),
                dirty: false,
                last_save_at: now,
                last_refresh_at: None,
                refresh_running: false,
            }),
            start_gate: TokioMutex::new(StartGate::new()),
            changes,
        });
        hub.refresh().await;
        Ok(hub)
    }

    /// Relists backend runtimes and updates the last known state.
    pub async fn refresh(&self) {
        let before_versions = {
            let inner = self.lock();
            inner.op_versions.clone()
        };
        let listed = self.backend.list().await;
        let now = self.now();
        let mut inner = self.lock();
        match listed {
            Ok(found) => {
                let memory_fallback = inner.limits.memory_mb;
                let runtimes: Vec<Runtime> =
                    found.iter().map(|space| space.runtime.clone()).collect();
                let reconciled = reconcile(&inner.state, &runtimes);
                let mut fresh_attached = BTreeMap::new();
                for (id, runtime) in reconciled.attached {
                    let memory_mb = memory_for(&found, &runtime, memory_fallback);
                    fresh_attached.insert(id, SpaceRuntime { runtime, memory_mb });
                }
                let mut runtime_map = BTreeMap::new();
                for id in inner.state.spaces.keys().copied() {
                    if version_changed(&before_versions, &inner, id) {
                        if let Some(existing) = inner.runtime.get(&id) {
                            runtime_map.insert(id, existing.clone());
                        }
                    } else if let Some(fresh) = fresh_attached.get(&id) {
                        runtime_map.insert(id, fresh.clone());
                    }
                }
                let orphans = reconciled
                    .orphans
                    .into_iter()
                    .filter(
                        |runtime| match SpaceId::from_container_name(&runtime.name) {
                            Some(id) => {
                                !version_changed(&before_versions, &inner, id)
                                    && !inner.ops.contains_key(&id)
                            }
                            None => true,
                        },
                    )
                    .map(|runtime| {
                        let memory_mb = memory_for(&found, &runtime, memory_fallback);
                        SpaceRuntime { runtime, memory_mb }
                    })
                    .collect();
                inner.runtime = runtime_map;
                inner.orphans = orphans;
                inner.backend_error = None;
                inner.last_refresh_at = Some(now);
                inner.refresh_running = false;
                drop(inner);
                self.bump();
            }
            Err(error) => {
                inner.backend_error = Some(error.message);
                inner.last_refresh_at = Some(now);
                inner.refresh_running = false;
                drop(inner);
                self.bump();
            }
        }
    }
}

fn version_changed(before: &BTreeMap<SpaceId, u64>, inner: &Inner, id: SpaceId) -> bool {
    let old = match before.get(&id) {
        Some(value) => *value,
        None => 0,
    };
    let current = match inner.op_versions.get(&id) {
        Some(value) => *value,
        None => 0,
    };
    old != current
}

fn memory_for(found: &[SpaceRuntime], runtime: &Runtime, fallback: u64) -> u64 {
    found
        .iter()
        .find(|space| space.runtime.runtime_id == runtime.runtime_id)
        .map_or(fallback, |space| space.memory_mb)
}
