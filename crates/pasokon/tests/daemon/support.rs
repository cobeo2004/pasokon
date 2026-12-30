use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;
use pasokon::backend::fake::FakeBackend;
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend, SpaceRuntime};
use pasokon::daemon::{Clock, Hub, SpaceStatus, SpaceView, Store};
use pasokon_core::{
    AgentRef, Backend, Binding, CoreError, DockerMemory, Guest, Limits, Power, SpaceId, State,
};
use tempfile::TempDir;

pub struct ManualClock {
    now: AtomicU64,
}

impl ManualClock {
    pub fn new(start: u64) -> Self {
        Self {
            now: AtomicU64::new(start),
        }
    }

    pub fn set(&self, value: u64) {
        self.now.store(value, Ordering::SeqCst);
    }

    pub fn advance(&self, delta: u64) {
        let current = self.now.load(Ordering::SeqCst);
        self.now
            .store(current.saturating_add(delta), Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

pub fn limits(max_running: u32) -> Limits {
    Limits {
        max_running,
        ..Limits::default()
    }
}

pub fn state_path(dir: &TempDir) -> std::path::PathBuf {
    dir.path().join("state.json")
}

pub fn store(dir: &TempDir) -> Store {
    Store::new(state_path(dir))
}

pub async fn open(
    fake: FakeBackend,
    dir: &TempDir,
    limits: Limits,
    clock: Arc<ManualClock>,
) -> Arc<Hub> {
    Hub::open(Arc::new(fake), store(dir), limits, clock)
        .await
        .unwrap()
}

pub async fn open_with_backend(
    backend: Arc<dyn SpaceBackend>,
    dir: &TempDir,
    limits: Limits,
    clock: Arc<ManualClock>,
) -> Arc<Hub> {
    Hub::open(backend, store(dir), limits, clock).await.unwrap()
}

pub fn agent(id: &str) -> AgentRef {
    AgentRef {
        id: id.to_string(),
        label: format!("Agent {id}"),
    }
}

pub fn binding(workspace_id: &str, name: &str, path: &str) -> Binding {
    Binding {
        workspace_id: workspace_id.to_string(),
        name: name.to_string(),
        path: path.to_string(),
    }
}

pub async fn create_desk(hub: &Arc<Hub>, name: &str) -> SpaceId {
    let (id, handle) = hub
        .create(name, Guest::Linux, None)
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");
    id
}

pub async fn create_bound(hub: &Arc<Hub>, name: &str, binding: Binding) -> SpaceId {
    let (id, handle) = hub
        .create(name, Guest::Linux, Some(binding))
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");
    id
}

pub async fn create_stopped(hub: &Arc<Hub>, name: &str) -> SpaceId {
    let id = create_desk(hub, name).await;
    hub.stop(id)
        .await
        .expect("stop starts")
        .wait()
        .await
        .expect("stop finishes");
    id
}

pub fn view(hub: &Arc<Hub>, id: SpaceId) -> SpaceView {
    hub.snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space in snapshot")
}

pub fn status(hub: &Arc<Hub>, id: SpaceId) -> SpaceStatus {
    view(hub, id).status
}

pub fn fail_disk(dir: &TempDir) {
    let path = state_path(dir);
    if path.is_file() {
        std::fs::remove_file(&path).unwrap();
    }
    if !path.exists() {
        std::fs::create_dir(&path).unwrap();
    }
}

pub fn restore_disk(dir: &TempDir) {
    let path = state_path(dir);
    if path.is_dir() {
        std::fs::remove_dir_all(&path).unwrap();
    }
}

pub fn saved_state(dir: &TempDir) -> Option<State> {
    let path = state_path(dir);
    let text = std::fs::read_to_string(path).ok()?;
    State::load(&text).ok()
}

pub fn record_runtime(fake: &FakeBackend, id: SpaceId, power: Power) -> SpaceRuntime {
    let runtime = pasokon_core::Runtime {
        runtime_id: format!("fake-{id}"),
        name: id.container_name(),
        power,
        created_at: Some(0),
    };
    let space = SpaceRuntime {
        runtime,
        memory_mb: 2048,
    };
    fake.add(space.clone());
    space
}

/// A FakeBackend wrapper whose `list` yields once, exposing start-gate races.
pub struct YieldingListBackend {
    inner: FakeBackend,
}

impl YieldingListBackend {
    pub fn new(inner: FakeBackend) -> Self {
        Self { inner }
    }
}

#[async_trait]
impl SpaceBackend for YieldingListBackend {
    fn kind(&self) -> Backend {
        self.inner.kind()
    }

    async fn list(&self) -> Result<Vec<SpaceRuntime>, CoreError> {
        let listed = self.inner.list().await;
        tokio::task::yield_now().await;
        listed
    }

    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError> {
        self.inner.memory().await
    }

    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError> {
        self.inner.create(request, progress).await
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.cancel_create(id).await
    }

    async fn start(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.start(id).await
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.pause(id).await
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.stop(id).await
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.delete(id).await
    }

    async fn connect(&self, id: SpaceId) -> Result<cua_spacesd_client::SpacesdClient, CoreError> {
        self.inner.connect(id).await
    }
}
