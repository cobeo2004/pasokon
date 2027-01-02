use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend, SpaceLogs, SpaceRuntime};
use pasokon_core::{Backend, CoreError, DockerMemory, SpaceId};
use tokio::sync::Notify;

#[derive(Clone)]
pub struct Gate {
    entered: Arc<Notify>,
    release: Arc<Notify>,
}

impl Gate {
    pub async fn wait_entered(&self) {
        self.entered.notified().await;
    }

    pub fn release(&self) {
        self.release.notify_one();
    }
}

#[derive(Clone)]
pub struct GatedBackend {
    inner: FakeBackend,
    gates: Arc<Mutex<HashMap<Op, VecDeque<Gate>>>>,
}

impl GatedBackend {
    pub fn new(inner: FakeBackend) -> Self {
        Self {
            inner,
            gates: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn gate_next(&self, op: Op) -> Gate {
        let gate = Gate {
            entered: Arc::new(Notify::new()),
            release: Arc::new(Notify::new()),
        };
        let mut gates = self.lock();
        gates.entry(op).or_default().push_back(gate.clone());
        gate
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Op, VecDeque<Gate>>> {
        match self.gates.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    async fn pass(&self, op: Op) {
        let gate = {
            let mut gates = self.lock();
            gates.get_mut(&op).and_then(|queue| queue.pop_front())
        };
        if let Some(gate) = gate {
            gate.entered.notify_one();
            gate.release.notified().await;
        }
    }
}

#[async_trait]
impl SpaceBackend for GatedBackend {
    fn kind(&self) -> Backend {
        self.inner.kind()
    }

    async fn list(&self) -> Result<Vec<SpaceRuntime>, CoreError> {
        self.pass(Op::List).await;
        self.inner.list().await
    }

    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError> {
        self.pass(Op::Memory).await;
        self.inner.memory().await
    }

    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError> {
        self.pass(Op::Create).await;
        self.inner.create(request, progress).await
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        self.pass(Op::CancelCreate).await;
        self.inner.cancel_create(id).await
    }

    async fn start(&self, id: SpaceId) -> Result<(), CoreError> {
        self.pass(Op::Start).await;
        self.inner.start(id).await
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        self.pass(Op::Pause).await;
        self.inner.pause(id).await
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.pass(Op::Stop).await;
        self.inner.stop(id).await
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.pass(Op::Delete).await;
        self.inner.delete(id).await
    }

    async fn connect(&self, id: SpaceId) -> Result<cua_spacesd_client::SpacesdClient, CoreError> {
        self.pass(Op::Connect).await;
        self.inner.connect(id).await
    }

    async fn logs(&self, id: SpaceId) -> Result<SpaceLogs, CoreError> {
        self.inner.logs(id).await
    }

    async fn set_host_port(&self, id: SpaceId, port: Option<u16>) -> Result<(), CoreError> {
        self.inner.set_host_port(id, port).await
    }
}
