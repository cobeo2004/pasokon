//! The Hub struct, its locked inner state and shared persistence helpers.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use pasokon_core::{CoreError, Limits, SpaceId, StartGate, State};
use tokio::sync::{oneshot, watch};

use crate::backend::{CreateProgress, SpaceBackend, live_spaces};
use crate::daemon::clock::Clock;
use crate::daemon::store::Store;

use super::types::{Operation, OperationHandle, save_failed};

/// The state of one running Space operation.
pub(crate) struct OpState {
    pub(crate) kind: Operation,
    pub(crate) detail: Option<CreateProgress>,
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
    pub(crate) runtime: BTreeMap<SpaceId, crate::backend::SpaceRuntime>,
    pub(crate) orphans: Vec<crate::backend::SpaceRuntime>,
    pub(crate) ops: BTreeMap<SpaceId, OpState>,
    pub(crate) failures: BTreeMap<SpaceId, String>,
    pub(crate) calls: BTreeMap<u64, RunningCall>,
    pub(crate) next_call_id: u64,
    pub(crate) cancelled_creates: BTreeSet<SpaceId>,
    pub(crate) backend_error: Option<String>,
    pub(crate) state_set_aside: bool,
    pub(crate) dirty: bool,
    pub(crate) last_save_at: u64,
    pub(crate) last_refresh_at: Option<u64>,
    pub(crate) refresh_running: bool,
}

/// The daemon's hub of saved Spaces, backend state and running calls.
pub struct Hub {
    pub(crate) backend: Arc<dyn SpaceBackend>,
    pub(crate) store: Store,
    pub(crate) limits: Limits,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) inner: Mutex<Inner>,
    pub(crate) start_gate: tokio::sync::Mutex<StartGate>,
    pub(crate) changes: watch::Sender<u64>,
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

    pub(crate) async fn finish_operation(
        &self,
        id: SpaceId,
        result: Result<(), CoreError>,
        sender: oneshot::Sender<Result<(), CoreError>>,
    ) {
        {
            let mut inner = self.lock();
            inner.ops.remove(&id);
            match &result {
                Ok(()) => {
                    inner.failures.remove(&id);
                }
                Err(error) => {
                    inner.failures.insert(id, error.message.clone());
                }
            }
            self.bump();
        }
        self.refresh().await;
        let _ = sender.send(result);
    }

    pub(crate) async fn reserve_start(&self, id: SpaceId) -> Result<(), CoreError> {
        let mut gate = self.start_gate.lock().await;
        let found = self.backend.list().await?;
        let memory = self.backend.memory().await?;
        let live = live_spaces(&found);
        gate.reserve(id, &live, memory, &self.limits)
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
