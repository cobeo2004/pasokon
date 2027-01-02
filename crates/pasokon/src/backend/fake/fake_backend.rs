//! The in-memory backend struct and its SpaceBackend implementation.

use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use cua_spacesd_client::SpacesdClient;
use pasokon_core::{Backend, CoreError, DockerMemory, Power, Runtime, SpaceId};
use tokio::sync::Notify;
use tokio::task::yield_now;

use super::controls::Op;
use super::state::{FakeCreateGuard, SpaceEntry, State, failed, space_not_running};
use crate::backend::space_backend::SpaceBackend;
use crate::backend::types::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceLogs, SpaceRuntime,
};

/// An in-memory Space backend with injected memory totals and failures.
#[derive(Clone)]
pub struct FakeBackend {
    pub(super) state: Arc<Mutex<State>>,
    pub(super) notify: Arc<Notify>,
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

    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        State::lock_of(&self.state)
    }

    pub(super) fn wake(&self) {
        self.notify.notify_waiters();
        self.notify.notify_one();
    }

    pub(super) fn begin(&self, op: Op, id: Option<SpaceId>) -> Result<(), CoreError> {
        let (panic, error) = {
            let mut state = self.lock();
            state.calls.push((op, id));
            let panic = match state.panics.get_mut(&op) {
                Some(left) if *left > 0 => {
                    *left -= 1;
                    true
                }
                _ => false,
            };
            let error = state.fail.get_mut(&op).and_then(|queue| queue.pop_front());
            (panic, error)
        };
        if panic {
            panic!("test fake panicked on {op:?}");
        }
        match error {
            Some(error) => Err(error),
            None => Ok(()),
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
        let held = self.lock().begin_create(id, &name)?;
        let mut guard = FakeCreateGuard::new(self.state.clone(), id);
        progress(CreateProgress::new(CreatePhase::Preparing, None));
        yield_now().await;
        self.lock().check_cancel(id)?;
        progress(CreateProgress::new(CreatePhase::Pulling, Some(0.35)));
        yield_now().await;
        self.lock().check_cancel(id)?;
        self.lock().show_creating(id, request.memory_mb);
        progress(CreateProgress::new(CreatePhase::Creating, Some(0.6)));
        yield_now().await;
        self.wait_hold(id, held).await?;
        self.lock().check_cancel(id)?;
        progress(CreateProgress::new(CreatePhase::Booting, Some(0.75)));
        yield_now().await;
        self.lock().check_cancel(id)?;
        self.lock().set_create_power(id, Power::Running);
        progress(CreateProgress::new(
            CreatePhase::WaitingForServices,
            Some(0.85),
        ));
        yield_now().await;
        self.lock().check_cancel(id)?;
        progress(CreateProgress::new(CreatePhase::Connecting, Some(0.95)));
        yield_now().await;
        self.lock().check_cancel(id)?;
        let client = dummy_client().await?;
        let runtime = Runtime {
            runtime_id: format!("fake-{id}"),
            name,
            power: Power::Running,
            created_at: Some(0),
        };
        let created = self
            .lock()
            .finish_create(id, runtime, request.memory_mb, client)?;
        guard.disarm();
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
        let delay = {
            let mut state = self.lock();
            std::mem::take(&mut state.start_delay_ms)
        };
        if delay > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
        }
        self.begin(Op::Start, Some(id))?;
        self.lock().transition(id, |_| Ok(Power::Running))
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Op::Pause, Some(id))?;
        self.lock().transition(id, |power| match power {
            Power::Running | Power::Paused => Ok(Power::Paused),
            Power::Stopped => Err(space_not_running()),
        })
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Op::Stop, Some(id))?;
        self.lock().transition(id, |_| Ok(Power::Stopped))
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.begin(Op::Delete, Some(id))?;
        let mut state = self.lock();
        let index = state.position(&id.container_name())?;
        state.spaces.remove(index);
        state.clients.remove(&id);
        state.logs.remove(&id);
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

    async fn logs(&self, id: SpaceId) -> Result<SpaceLogs, CoreError> {
        self.begin(Op::Logs, Some(id))?;
        let state = self.lock();
        state.entry(id)?;
        Ok(state.logs.get(&id).cloned().unwrap_or_default())
    }

    async fn set_host_port(&self, id: SpaceId, port: Option<u16>) -> Result<(), CoreError> {
        self.lock().host_port_calls.push((id, port));
        self.begin(Op::SetHostPort, Some(id))?;
        let held = {
            let state = self.lock();
            let entry = state.entry(id)?;
            if port.is_some() && entry.runtime.power != Power::Running {
                return Err(space_not_running());
            }
            state.port_hold
        };
        self.wait_port_hold(held).await;
        let mut state = self.lock();
        let entry = state.entry_mut(id)?;
        if port.is_some() && entry.runtime.power != Power::Running {
            return Err(space_not_running());
        }
        entry.host_port = port;
        Ok(())
    }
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
