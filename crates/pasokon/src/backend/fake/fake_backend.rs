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

/// One call made to the fake backend: an operation and an optional Space id.
pub type Call = (Op, Option<SpaceId>);

#[derive(Default)]
struct State {
    total_mb: u64,
    used_by_others_mb: u64,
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

impl State {
    fn lock_of(state: &Arc<Mutex<State>>) -> MutexGuard<'_, State> {
        match state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn position(&self, name: &str) -> Result<usize, CoreError> {
        let indices: Vec<usize> = self
            .spaces
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| (entry.runtime.name == name).then_some(index))
            .collect();
        match indices.as_slice() {
            [] => Err(space_not_found()),
            [index] => Ok(*index),
            _ => Err(failed("More than one container has this name.")),
        }
    }

    fn entry(&self, id: SpaceId) -> Result<&SpaceEntry, CoreError> {
        let index = self.position(&id.container_name())?;
        self.spaces.get(index).ok_or_else(space_not_found)
    }

    fn entry_mut(&mut self, id: SpaceId) -> Result<&mut SpaceEntry, CoreError> {
        let index = self.position(&id.container_name())?;
        self.spaces.get_mut(index).ok_or_else(space_not_found)
    }
}

/// An in-memory Space backend with injected memory totals and failures.
#[derive(Clone)]
pub struct FakeBackend {
    state: Arc<Mutex<State>>,
    notify: Arc<Notify>,
}

/// A guard that holds the next create after `Creating` until released or cancelled.
pub struct CreateHoldGuard {
    state: Arc<Mutex<State>>,
    notify: Arc<Notify>,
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
        {
            let mut state = State::lock_of(&self.state);
            if state.hold == Some(self.hold) {
                state.hold = None;
            }
        }
        self.notify.notify_waiters();
        self.notify.notify_one();
    }
}

impl FakeBackend {
    /// Creates a fake backend reporting the given Docker memory totals.
    pub fn new(total_mb: u64, used_by_others_mb: u64) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                total_mb,
                used_by_others_mb,
                ..Default::default()
            })),
            notify: Arc::new(Notify::new()),
        }
    }

    /// Adds a ready-made or orphan runtime without a client.
    pub fn add(&self, space: SpaceRuntime) {
        self.lock().spaces.push(SpaceEntry {
            runtime: space.runtime,
            memory_mb: space.memory_mb,
        });
    }

    /// Makes the next call of `op` fail with `error`.
    pub fn fail_next(&self, op: Op, error: CoreError) {
        self.lock().fail.entry(op).or_default().push_back(error);
    }

    /// Makes creates wait after `Creating` until the guard is released or cancelled.
    pub fn hold_create(&self) -> CreateHoldGuard {
        let hold = {
            let mut state = self.lock();
            let hold = state.next_hold;
            state.next_hold = state.next_hold.wrapping_add(1);
            state.hold = Some(hold);
            hold
        };
        CreateHoldGuard {
            state: self.state.clone(),
            notify: self.notify.clone(),
            hold,
        }
    }

    /// Sets the client `connect` returns for a Space.
    pub fn set_client(&self, id: SpaceId, client: SpacesdClient) {
        self.lock().clients.insert(id, client);
    }

    /// Returns the calls made so far, oldest first.
    pub fn calls(&self) -> Vec<Call> {
        self.lock().calls.clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        State::lock_of(&self.state)
    }

    fn wake(&self) {
        self.notify.notify_waiters();
        self.notify.notify_one();
    }

    fn begin(&self, op: Op, id: Option<SpaceId>) -> Result<(), CoreError> {
        let mut state = self.lock();
        state.calls.push((op, id));
        match state.fail.get_mut(&op).and_then(|queue| queue.pop_front()) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn transition(
        &self,
        id: SpaceId,
        change: impl FnOnce(Power) -> Result<Power, CoreError>,
    ) -> Result<(), CoreError> {
        let mut state = self.lock();
        let entry = state.entry_mut(id)?;
        entry.runtime.power = change(entry.runtime.power)?;
        Ok(())
    }

    fn begin_create(&self, id: SpaceId, name: &str) -> Result<Option<u64>, CoreError> {
        let mut state = self.lock();
        if state.spaces.iter().any(|entry| entry.runtime.name == name)
            || state.creating.contains_key(&id)
        {
            return Err(invalid("A Space with this id already exists."));
        }
        state.creating.insert(id, false);
        Ok(state.hold)
    }

    fn check_cancel(&self, id: SpaceId) -> Result<(), CoreError> {
        let mut state = self.lock();
        if take_cancelled(&mut state, id) {
            Err(cancelled())
        } else {
            state.creating.insert(id, false);
            Ok(())
        }
    }

    fn finish_create(
        &self,
        id: SpaceId,
        runtime: Runtime,
        memory_mb: u64,
        client: SpacesdClient,
    ) -> Result<SpaceRuntime, CoreError> {
        let mut state = self.lock();
        if take_cancelled(&mut state, id) {
            return Err(cancelled());
        }
        state.creating.remove(&id);
        state.clients.insert(id, client);
        let runtime = SpaceRuntime { runtime, memory_mb };
        state.spaces.push(SpaceEntry {
            runtime: runtime.runtime.clone(),
            memory_mb,
        });
        Ok(runtime)
    }

    async fn wait_hold(&self, id: SpaceId, held: Option<u64>) -> Result<(), CoreError> {
        let Some(held) = held else {
            return Ok(());
        };
        loop {
            let notified = self.notify.notified();
            {
                let mut state = self.lock();
                if take_cancelled(&mut state, id) {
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
        self.begin(Op::List, None)?;
        let state = self.lock();
        Ok(state.spaces.iter().map(SpaceEntry::as_runtime).collect())
    }

    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError> {
        self.begin(Op::Memory, None)?;
        let state = self.lock();
        Ok(Some(DockerMemory {
            total_mb: state.total_mb,
            used_by_others_mb: state.used_by_others_mb,
        }))
    }

    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError> {
        let id = request.id;
        self.begin(Op::Create, Some(id))?;
        let name = id.container_name();
        let held = self.begin_create(id, &name)?;
        progress(CreateProgress::new(CreatePhase::Preparing, None));
        progress(CreateProgress::new(CreatePhase::Pulling, Some(0.35)));
        progress(CreateProgress::new(CreatePhase::Creating, Some(0.6)));
        self.wait_hold(id, held).await?;
        self.check_cancel(id)?;
        progress(CreateProgress::new(CreatePhase::Booting, Some(0.75)));
        progress(CreateProgress::new(
            CreatePhase::WaitingForServices,
            Some(0.85),
        ));
        progress(CreateProgress::new(CreatePhase::Connecting, Some(0.95)));
        let client = dummy_client().await?;
        let runtime = Runtime {
            runtime_id: format!("fake-{id}"),
            name,
            power: Power::Running,
            created_at: Some(0),
        };
        let created = self.finish_create(id, runtime, request.memory_mb, client)?;
        progress(CreateProgress::new(CreatePhase::Ready, Some(1.0)));
        Ok(created)
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Op::CancelCreate, Some(id))?;
        {
            let mut state = self.lock();
            if let Some(cancelled) = state.creating.get_mut(&id) {
                *cancelled = true;
            } else {
                return Ok(());
            }
        }
        self.wake();
        Ok(())
    }

    async fn start(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Op::Start, Some(id))?;
        self.transition(id, |_| Ok(Power::Running))
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Op::Pause, Some(id))?;
        self.transition(id, |power| match power {
            Power::Running | Power::Paused => Ok(Power::Paused),
            Power::Stopped => Err(space_not_running()),
        })
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Op::Stop, Some(id))?;
        self.transition(id, |_| Ok(Power::Stopped))
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Op::Delete, Some(id))?;
        let mut state = self.lock();
        let index = state.position(&id.container_name())?;
        state.spaces.remove(index);
        state.clients.remove(&id);
        Ok(())
    }

    async fn connect(&self, id: SpaceId) -> Result<SpacesdClient, CoreError> {
        self.begin(Op::Connect, Some(id))?;
        let state = self.lock();
        let entry = state.entry(id)?;
        if entry.runtime.power != Power::Running {
            return Err(space_not_running());
        }
        state
            .clients
            .get(&id)
            .cloned()
            .ok_or_else(|| failed("No client was set for this Space."))
    }
}

fn take_cancelled(state: &mut State, id: SpaceId) -> bool {
    let cancelled = matches!(state.creating.get(&id), Some(true));
    if cancelled {
        state.creating.remove(&id);
    }
    cancelled
}

async fn dummy_client() -> Result<SpacesdClient, CoreError> {
    let options = cua_spacesd_client::ConnectOptions::parse("http://127.0.0.1:3211")
        .map_err(|_| failed("The client could not be built."))?
        .probe(false)
        .transport(cua_spacesd_client::TransportPreference::Native);
    SpacesdClient::connect(options)
        .await
        .map_err(|_| failed("The client could not be built."))
}

fn failed(message: &str) -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, message)
}

fn invalid(message: &str) -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, message)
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
