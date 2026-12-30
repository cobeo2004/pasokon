//! The in-memory backend that follows the Space backend rules.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use cua_spacesd_client::SpacesdClient;
use pasokon_core::{Backend, CoreError, DockerMemory, ErrorCode, Power, Runtime, SpaceId};
use tokio::sync::Notify;

use crate::backend::space_backend::SpaceBackend;
use crate::backend::types::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceRuntime,
};

/// An operation that `fail_next` can make fail once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Op {
    /// `list`.
    List,
    /// `memory`.
    Memory,
    /// `create`.
    Create,
    /// `cancel_create`.
    CancelCreate,
    /// `start`.
    Start,
    /// `pause`.
    Pause,
    /// `stop`.
    Stop,
    /// `delete`.
    Delete,
    /// `connect`.
    Connect,
}

/// One call made to the fake backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// `list`.
    List,
    /// `memory`.
    Memory,
    /// `create` for an id.
    Create(SpaceId),
    /// `cancel_create` for an id.
    CancelCreate(SpaceId),
    /// `start` for an id.
    Start(SpaceId),
    /// `pause` for an id.
    Pause(SpaceId),
    /// `stop` for an id.
    Stop(SpaceId),
    /// `delete` for an id.
    Delete(SpaceId),
    /// `connect` for an id.
    Connect(SpaceId),
}

struct Inner {
    total_mb: u64,
    used_by_others_mb: u64,
    state: Mutex<State>,
    notify: Notify,
}

struct State {
    spaces: Vec<SpaceEntry>,
    creating: BTreeMap<SpaceId, bool>,
    clients: BTreeMap<SpaceId, SpacesdClient>,
    hold: Option<u64>,
    next_hold: u64,
    fail: BTreeMap<Op, VecDeque<CoreError>>,
    calls: Vec<Call>,
}

struct SpaceEntry {
    runtime: Runtime,
    memory_mb: u64,
}

impl SpaceEntry {
    fn as_runtime(&self) -> SpaceRuntime {
        SpaceRuntime {
            runtime: self.runtime.clone(),
            memory_mb: self.memory_mb,
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn wake(&self) {
        self.notify.notify_waiters();
        self.notify.notify_one();
    }
}

/// An in-memory Space backend with injected memory totals and failures.
#[derive(Clone)]
pub struct FakeBackend {
    inner: Arc<Inner>,
}

/// A guard that holds the next create after `Creating` until released or cancelled.
pub struct CreateHoldGuard {
    inner: Arc<Inner>,
    hold: u64,
}

impl CreateHoldGuard {
    /// Releases the held create so it continues.
    pub fn release(self) {
        drop(self);
    }
}

impl Drop for CreateHoldGuard {
    fn drop(&mut self) {
        let mut state = self.inner.lock();
        if state.hold == Some(self.hold) {
            state.hold = None;
        }
        drop(state);
        self.inner.wake();
    }
}

impl FakeBackend {
    /// Creates a fake backend reporting the given Docker memory totals.
    pub fn new(total_mb: u64, used_by_others_mb: u64) -> Self {
        Self {
            inner: Arc::new(Inner {
                total_mb,
                used_by_others_mb,
                state: Mutex::new(State {
                    spaces: Vec::new(),
                    creating: BTreeMap::new(),
                    clients: BTreeMap::new(),
                    hold: None,
                    next_hold: 0,
                    fail: BTreeMap::new(),
                    calls: Vec::new(),
                }),
                notify: Notify::new(),
            }),
        }
    }

    /// Adds a ready-made or orphan runtime without a client.
    pub fn add(&self, space: SpaceRuntime) {
        let mut state = self.inner.lock();
        state.spaces.push(SpaceEntry {
            runtime: space.runtime,
            memory_mb: space.memory_mb,
        });
    }

    /// Makes the next call of `op` fail with `error`.
    pub fn fail_next(&self, op: Op, error: CoreError) {
        let mut state = self.inner.lock();
        state.fail.entry(op).or_default().push_back(error);
    }

    /// Makes creates wait after `Creating` until the guard is released or cancelled.
    pub fn hold_create(&self) -> CreateHoldGuard {
        let mut state = self.inner.lock();
        let hold = state.next_hold;
        state.next_hold = state.next_hold.wrapping_add(1);
        state.hold = Some(hold);
        drop(state);
        CreateHoldGuard {
            inner: self.inner.clone(),
            hold,
        }
    }

    /// Sets the client `connect` returns for a Space.
    pub fn set_client(&self, id: SpaceId, client: SpacesdClient) {
        let mut state = self.inner.lock();
        state.clients.insert(id, client);
    }

    /// Returns the calls made so far, oldest first.
    pub fn calls(&self) -> Vec<Call> {
        self.inner.lock().calls.clone()
    }

    fn begin(&self, call: Call, op: Op) -> Result<(), CoreError> {
        let mut state = self.inner.lock();
        state.calls.push(call);
        let failure = state.fail.get_mut(&op).and_then(|queue| queue.pop_front());
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn position(state: &State, name: &str) -> Result<usize, CoreError> {
        let mut found = None;
        let mut count = 0usize;
        for (index, entry) in state.spaces.iter().enumerate() {
            if entry.runtime.name == name {
                count += 1;
                if found.is_none() {
                    found = Some(index);
                }
            }
        }
        match (count, found) {
            (0, _) => Err(space_not_found()),
            (1, Some(index)) => Ok(index),
            _ => Err(CoreError::new(
                ErrorCode::BackendFailed,
                "More than one container has this name.",
            )),
        }
    }

    fn take_cancelled(state: &mut State, id: SpaceId) -> bool {
        if state.creating.get(&id).is_some_and(|cancelled| *cancelled) {
            state.creating.remove(&id);
            true
        } else {
            false
        }
    }

    async fn wait_hold(&self, id: SpaceId, held: Option<u64>) -> Result<(), CoreError> {
        let Some(held) = held else {
            return Ok(());
        };
        loop {
            let notified = self.inner.notify.notified();
            {
                let mut state = self.inner.lock();
                if Self::take_cancelled(&mut state, id) {
                    return Err(cancelled());
                }
                if state.hold != Some(held) {
                    return Ok(());
                }
            }
            notified.await;
        }
    }
}

#[async_trait]
impl SpaceBackend for FakeBackend {
    fn kind(&self) -> Backend {
        Backend::Docker
    }

    async fn list(&self) -> Result<Vec<SpaceRuntime>, CoreError> {
        self.begin(Call::List, Op::List)?;
        let state = self.inner.lock();
        Ok(state.spaces.iter().map(SpaceEntry::as_runtime).collect())
    }

    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError> {
        self.begin(Call::Memory, Op::Memory)?;
        Ok(Some(DockerMemory {
            total_mb: self.inner.total_mb,
            used_by_others_mb: self.inner.used_by_others_mb,
        }))
    }

    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError> {
        let id = request.id;
        self.begin(Call::Create(id), Op::Create)?;
        let name = id.container_name();
        let held = {
            let mut state = self.inner.lock();
            if state.spaces.iter().any(|entry| entry.runtime.name == name)
                || state.creating.contains_key(&id)
            {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "A Space with this id already exists.",
                ));
            }
            state.creating.insert(id, false);
            state.hold
        };
        progress(CreateProgress::new(CreatePhase::Preparing, None));
        progress(CreateProgress::new(CreatePhase::Pulling, Some(0.35)));
        progress(CreateProgress::new(CreatePhase::Creating, Some(0.6)));
        self.wait_hold(id, held).await?;
        {
            let mut state = self.inner.lock();
            if Self::take_cancelled(&mut state, id) {
                return Err(cancelled());
            }
            state.creating.insert(id, false);
        }
        progress(CreateProgress::new(CreatePhase::Booting, Some(0.75)));
        progress(CreateProgress::new(
            CreatePhase::WaitingForServices,
            Some(0.85),
        ));
        progress(CreateProgress::new(CreatePhase::Connecting, Some(0.95)));
        let client = dummy_client().await?;
        let runtime = Runtime {
            runtime_id: format!("fake-{id}"),
            name: name.clone(),
            power: Power::Running,
            created_at: Some(0),
        };
        {
            let mut state = self.inner.lock();
            if Self::take_cancelled(&mut state, id) {
                return Err(cancelled());
            }
            state.creating.remove(&id);
            state.clients.insert(id, client);
            state.spaces.push(SpaceEntry {
                runtime: runtime.clone(),
                memory_mb: request.memory_mb,
            });
        }
        progress(CreateProgress::new(CreatePhase::Ready, Some(1.0)));
        Ok(SpaceRuntime {
            runtime,
            memory_mb: request.memory_mb,
        })
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Call::CancelCreate(id), Op::CancelCreate)?;
        let mut state = self.inner.lock();
        if let Some(cancelled) = state.creating.get_mut(&id) {
            *cancelled = true;
            drop(state);
            self.inner.wake();
        }
        Ok(())
    }

    async fn start(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Call::Start(id), Op::Start)?;
        let name = id.container_name();
        let mut state = self.inner.lock();
        let index = Self::position(&state, &name)?;
        let entry = state.spaces.get_mut(index).ok_or_else(space_not_found)?;
        if entry.runtime.power != Power::Running {
            entry.runtime.power = Power::Running;
        }
        Ok(())
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Call::Pause(id), Op::Pause)?;
        let name = id.container_name();
        let mut state = self.inner.lock();
        let index = Self::position(&state, &name)?;
        let entry = state.spaces.get_mut(index).ok_or_else(space_not_found)?;
        match entry.runtime.power {
            Power::Running => {
                entry.runtime.power = Power::Paused;
                Ok(())
            }
            Power::Paused => Ok(()),
            Power::Stopped => Err(space_not_running()),
        }
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Call::Stop(id), Op::Stop)?;
        let name = id.container_name();
        let mut state = self.inner.lock();
        let index = Self::position(&state, &name)?;
        let entry = state.spaces.get_mut(index).ok_or_else(space_not_found)?;
        entry.runtime.power = Power::Stopped;
        Ok(())
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Call::Delete(id), Op::Delete)?;
        let name = id.container_name();
        let mut state = self.inner.lock();
        let index = Self::position(&state, &name)?;
        state.spaces.remove(index);
        state.clients.remove(&id);
        Ok(())
    }

    async fn connect(&self, id: SpaceId) -> Result<SpacesdClient, CoreError> {
        self.begin(Call::Connect(id), Op::Connect)?;
        let name = id.container_name();
        let state = self.inner.lock();
        let index = Self::position(&state, &name)?;
        let entry = state.spaces.get(index).ok_or_else(space_not_found)?;
        if entry.runtime.power != Power::Running {
            return Err(space_not_running());
        }
        state.clients.get(&id).cloned().ok_or_else(|| {
            CoreError::new(
                ErrorCode::BackendFailed,
                "No client was set for this Space.",
            )
        })
    }
}

async fn dummy_client() -> Result<SpacesdClient, CoreError> {
    let options = cua_spacesd_client::ConnectOptions::parse("http://127.0.0.1:3211")
        .map_err(|_| CoreError::new(ErrorCode::BackendFailed, "The client could not be built."))?
        .probe(false)
        .transport(cua_spacesd_client::TransportPreference::Native);
    SpacesdClient::connect(options)
        .await
        .map_err(|_| CoreError::new(ErrorCode::BackendFailed, "The client could not be built."))
}

fn space_not_found() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")
}

fn space_not_running() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotRunning, "The space is not running.")
}

fn cancelled() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The create was cancelled.")
}
