//! Opening the hub and reconciling saved Spaces with live runtimes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use pasokon_core::{CoreError, Limits, Runtime, SpaceId, StartGate, reconcile};
use tokio::sync::{Mutex as TokioMutex, watch};

use crate::backend::{SpaceBackend, SpaceRuntime};
use crate::daemon::clock::Clock;
use crate::daemon::store::Store;
use crate::mcp::Mode;
use crate::remote::Remotes;

use super::state::{Hub, Inner};

/// How long opening waits for the first list; it goes on in the background.
const FIRST_LIST: std::time::Duration = std::time::Duration::from_secs(5);

impl Hub {
    /// Loads saved state, reconciles it with the backend and returns the hub.
    pub async fn open(
        backend: Arc<dyn SpaceBackend>,
        store: Store,
        limits: Limits,
        clock: Arc<dyn Clock>,
    ) -> Result<Arc<Self>, CoreError> {
        limits.validate()?;
        let loaded = store.load()?;
        let remotes = Remotes::from_state(&loaded.state);
        let now = clock.now();
        let (changes, _receiver) = watch::channel(0u64);
        let hub = Arc::new(Self {
            backend,
            store,
            clock,
            inner: Mutex::new(Inner {
                state: loaded.state,
                limits,
                mcp_mode: Mode::CodeMode,
                runtime: BTreeMap::new(),
                orphans: Vec::new(),
                orphan_ops: std::collections::BTreeSet::new(),
                ops: BTreeMap::new(),
                op_versions: BTreeMap::new(),
                failures: BTreeMap::new(),
                projects: BTreeMap::new(),
                calls: BTreeMap::new(),
                next_call_id: 0,
                next_op_serial: 0,
                cancelled_creates: std::collections::BTreeSet::new(),
                cancel_errors: BTreeMap::new(),
                backend_error: None,
                state_set_aside: loaded.set_aside.is_some(),
                dirty: false,
                last_save_at: now,
                last_refresh_at: None,
                refresh_running: false,
                last_remote_check_at: None,
                remote_round_running: false,
                listed_once: false,
                closing: false,
                ports: BTreeMap::new(),
                ports_checked: BTreeSet::new(),
                ports_worker: false,
            }),
            start_gate: TokioMutex::new(StartGate::new()),
            changes,
            remotes,
            host_ports: Mutex::new(crate::daemon::host_ports::HostPorts::default()),
            port_turns: Mutex::new(BTreeMap::new()),
            self_ref: Mutex::new(None),
        });
        if let Ok(mut slot) = hub.self_ref.lock() {
            *slot = Some(Arc::downgrade(&hub));
        }
        hub.lock().refresh_running = true;
        let runner = Arc::clone(&hub);
        let watcher = Arc::clone(&hub);
        let first = tokio::spawn(async move {
            if tokio::spawn(async move { runner.refresh().await })
                .await
                .is_err()
            {
                watcher.lock().refresh_running = false;
            }
        });
        // A Docker that accepts and never answers must not hold up the start.
        if tokio::time::timeout(FIRST_LIST, first).await.is_err() {
            let mut inner = hub.lock();
            if inner.refresh_running {
                inner.backend_error = Some("Docker is not answering.".to_string());
            }
            drop(inner);
            hub.bump();
        }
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
                    let remote = inner
                        .state
                        .spaces
                        .get(&id)
                        .is_some_and(|record| record.backend == pasokon_core::Backend::Remote);
                    if remote || version_changed(&before_versions, &inner, id) {
                        if let Some(existing) = inner.runtime.get(&id) {
                            runtime_map.insert(id, existing.clone());
                        }
                    } else if let Some(fresh) = fresh_attached.get(&id) {
                        runtime_map.insert(id, fresh.clone());
                    }
                }
                let mut orphans = Vec::new();
                let mut preserved = BTreeSet::new();
                for runtime in reconciled.orphans {
                    let parsed = SpaceId::from_container_name(&runtime.name);
                    let stale = parsed.is_some_and(|id| {
                        version_changed(&before_versions, &inner, id) || inner.ops.contains_key(&id)
                    });
                    if stale {
                        if let Some(id) = parsed
                            && preserved.insert(id)
                        {
                            for existing in &inner.orphans {
                                if SpaceId::from_container_name(&existing.runtime.name) == Some(id)
                                {
                                    orphans.push(existing.clone());
                                }
                            }
                        }
                    } else {
                        let memory_mb = memory_for(&found, &runtime, memory_fallback);
                        orphans.push(SpaceRuntime { runtime, memory_mb });
                    }
                }
                inner.runtime = runtime_map;
                inner.orphans = orphans;
                inner.backend_error = None;
                inner.listed_once = true;
                inner.last_refresh_at = Some(now);
                inner.refresh_running = false;
                drop(inner);
                self.bump();
                self.after_refresh(true);
            }
            Err(error) => {
                inner.backend_error = Some(error.message);
                inner.last_refresh_at = Some(now);
                inner.refresh_running = false;
                drop(inner);
                self.bump();
                self.after_refresh(false);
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
