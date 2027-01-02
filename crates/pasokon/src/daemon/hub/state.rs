//! The Hub struct, its locked inner state and shared persistence helpers.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use pasokon_core::{CoreError, Limits, Power, SpaceId, StartGate, State};
use tokio::sync::{Mutex as TokioMutex, oneshot, watch};

use crate::backend::{CreateProgress, SpaceBackend, SpaceRuntime, live_spaces};
use crate::daemon::clock::Clock;
use crate::daemon::host_ports::HostPorts;
use crate::daemon::store::Store;
use crate::mcp::Mode;
use crate::remote::Remotes;

use super::port_support::PortEntry;
use super::project_types::ProjectLive;
use super::types::{Operation, OperationHandle, daemon_not_running_error, save_failed};

/// How the start gate should treat a Space's listed entry before reserving.
#[derive(Clone, Copy)]
pub(crate) enum GateEntry {
    /// Use the listed entry as it is.
    AsIs,
    /// List the Space as stopped while keeping its memory size.
    Stopped,
    /// Leave the Space out of the list.
    Omitted,
}

/// The state of one running Space operation.
pub(crate) struct OpState {
    pub(crate) kind: Operation,
    pub(crate) detail: Option<CreateProgress>,
    pub(crate) by_person: bool,
    pub(crate) paused_before: Option<bool>,
    pub(crate) serial: u64,
    pub(crate) gate_accepted: bool,
}

/// One running agent call registered on a Space.
pub(crate) struct RunningCall {
    pub(crate) space_id: SpaceId,
    pub(crate) error: Option<CoreError>,
    pub(crate) cancelled: tokio_util::sync::CancellationToken,
}

/// All mutable hub state behind one standard-library mutex.
pub(crate) struct Inner {
    pub(crate) state: State,
    pub(crate) limits: Limits,
    pub(crate) mcp_mode: Mode,
    pub(crate) runtime: BTreeMap<SpaceId, SpaceRuntime>,
    pub(crate) orphans: Vec<SpaceRuntime>,
    pub(crate) orphan_ops: BTreeSet<String>,
    pub(crate) ops: BTreeMap<SpaceId, OpState>,
    pub(crate) op_versions: BTreeMap<SpaceId, u64>,
    pub(crate) failures: BTreeMap<SpaceId, String>,
    pub(crate) projects: BTreeMap<SpaceId, ProjectLive>,
    pub(crate) calls: BTreeMap<u64, RunningCall>,
    pub(crate) next_call_id: u64,
    pub(crate) next_op_serial: u64,
    pub(crate) cancelled_creates: BTreeSet<SpaceId>,
    pub(crate) cancel_errors: BTreeMap<SpaceId, CoreError>,
    pub(crate) backend_error: Option<String>,
    pub(crate) state_set_aside: bool,
    pub(crate) dirty: bool,
    pub(crate) last_save_at: u64,
    pub(crate) last_refresh_at: Option<u64>,
    pub(crate) refresh_running: bool,
    pub(crate) last_remote_check_at: Option<u64>,
    pub(crate) remote_round_running: bool,
    pub(crate) listed_once: bool,
    pub(crate) closing: bool,
    pub(crate) ports: BTreeMap<SpaceId, PortEntry>,
    pub(crate) ports_checked: BTreeSet<SpaceId>,
    pub(crate) ports_worker: bool,
}

/// The daemon's hub of saved Spaces, backend state and running calls.
pub struct Hub {
    pub(crate) backend: Arc<dyn SpaceBackend>,
    pub(crate) store: Store,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) inner: Mutex<Inner>,
    pub(crate) start_gate: tokio::sync::Mutex<StartGate>,
    pub(crate) changes: watch::Sender<u64>,
    pub(crate) remotes: Remotes,
    pub(crate) host_ports: Mutex<HostPorts>,
    pub(crate) port_turns: Mutex<BTreeMap<SpaceId, Arc<TokioMutex<()>>>>,
    pub(crate) self_ref: Mutex<Option<Weak<Self>>>,
}

/// How a watched operation task ended.
pub(crate) enum OpEnd {
    /// Finish normally: clear the busy mark, record any failure and refresh.
    Finish(Result<(), CoreError>),
    /// Finish normally without clearing an earlier failure on success.
    FinishKeepFailure(Result<(), CoreError>),
    /// The body already updated the hub; only deliver the result handle.
    Quiet(Result<(), CoreError>),
}

impl Hub {
    pub(crate) fn lock(&self) -> MutexGuard<'_, Inner> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    pub(crate) fn now(&self) -> u64 {
        self.clock.now()
    }

    pub(crate) fn bump(&self) {
        self.changes
            .send_modify(|value| *value = value.saturating_add(1));
    }

    pub(crate) fn persist(&self, inner: &mut Inner) -> bool {
        let now = self.now();
        match self.store.save(&inner.state) {
            Ok(()) => {
                inner.dirty = false;
                inner.last_save_at = now;
                true
            }
            Err(_) => {
                inner.dirty = true;
                false
            }
        }
    }

    pub(crate) fn commit(&self, inner: &mut Inner, previous: State) -> Result<(), CoreError> {
        if self.persist(inner) {
            Ok(())
        } else {
            inner.state = previous;
            Err(save_failed())
        }
    }

    pub(crate) fn op_channel(
        &self,
        id: SpaceId,
    ) -> (OperationHandle, oneshot::Sender<Result<(), CoreError>>) {
        let (sender, receiver) = oneshot::channel();
        (OperationHandle::new(id, receiver), sender)
    }

    pub(crate) fn completed_handle(&self, id: SpaceId) -> OperationHandle {
        let (handle, sender) = self.op_channel(id);
        let _ = sender.send(Ok(()));
        handle
    }

    pub(crate) fn mark_gate_accepted(&self, id: SpaceId, serial: u64) -> bool {
        let marked = {
            let mut inner = self.lock();
            match inner.ops.get_mut(&id) {
                Some(op) if op.serial == serial => {
                    op.gate_accepted = true;
                    true
                }
                _ => false,
            }
        };
        if marked {
            self.bump();
        }
        marked
    }

    pub(crate) async fn refuse_operation(&self, id: SpaceId, serial: u64) {
        let removed = {
            let mut inner = self.lock();
            if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                inner.ops.remove(&id);
                touch_op_version(&mut inner, id);
                true
            } else {
                false
            }
        };
        if removed {
            self.bump();
            self.refresh().await;
        }
    }

    pub(crate) async fn reserve_start(
        &self,
        id: SpaceId,
        entry: GateEntry,
    ) -> Result<Limits, CoreError> {
        let mut gate = self.start_gate.lock().await;
        let found = self.backend.list().await?;
        let memory = self.backend.memory().await?;
        let mut live = live_spaces(&found);
        match entry {
            GateEntry::AsIs => {}
            GateEntry::Stopped => {
                for space in &mut live {
                    if space.id == id {
                        space.power = Power::Stopped;
                    }
                }
            }
            GateEntry::Omitted => {
                live.retain(|space| space.id != id);
            }
        }
        let limits = {
            let inner = self.lock();
            inner.limits
        };
        gate.reserve(id, &live, memory, &limits)?;
        Ok(limits)
    }

    pub(crate) async fn release_start(&self, id: SpaceId) {
        let mut gate = self.start_gate.lock().await;
        gate.release(id);
    }

    /// Waits until the change counter is newer than `after`.
    pub async fn changed(&self, after: u64) -> u64 {
        let mut receiver = self.changes.subscribe();
        loop {
            let current = *receiver.borrow_and_update();
            if current > after {
                return current;
            }
            if receiver.changed().await.is_err() {
                return *receiver.borrow();
            }
        }
    }
}

pub(crate) fn ensure_open(inner: &Inner) -> Result<(), CoreError> {
    if inner.closing {
        Err(daemon_not_running_error())
    } else {
        Ok(())
    }
}

pub(crate) fn touch_op_version(inner: &mut Inner, id: SpaceId) {
    let version = inner.op_versions.entry(id).or_insert(0);
    *version = version.wrapping_add(1);
}
