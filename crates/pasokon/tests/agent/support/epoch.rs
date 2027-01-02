use std::sync::Arc;

use async_trait::async_trait;
use cua_spacesd_client::SpacesdClient;
use cua_spacesd_client::testing::{MockAuth, MockServer};
use pasokon::backend::fake::FakeBackend;
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend, SpaceLogs, SpaceRuntime};
use pasokon::daemon::{Clock, Hub, RunningServer, Store};
use pasokon_core::{Backend, CoreError, DockerMemory, Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::Notify;

use crate::harness::{Harness, ManualClock};
use crate::results::check_result;

pub const HUMAN: &str = "Human is in control.";
pub const INVALID: &str = "The request is not valid.";

pub async fn call_tool(
    harness: &Harness,
    name: &str,
    id: SpaceId,
    epoch: Option<Value>,
    args: Value,
) -> crate::http::Response {
    let mut body = json!({
        "space": {"id": id.to_string()},
        "agent": {"id": "agent-a", "label": "Agent A"},
        "args": args
    });
    if let Some(epoch) = epoch {
        body["epoch"] = epoch;
    }
    harness
        .request_tool(name, &harness.agent_headers(), &body.to_string())
        .await
}

pub async fn space_epoch(harness: &Harness, id: SpaceId) -> u64 {
    let response = call_tool(harness, "space_info", id, None, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = response.json()["result"].clone();
    check_result("space_info", &result);
    result["epoch"].as_u64().expect("epoch")
}

pub struct PauseHold {
    inner: FakeBackend,
    entered: Arc<Notify>,
    release: Arc<Notify>,
}

impl PauseHold {
    pub fn new(inner: FakeBackend) -> Arc<Self> {
        Arc::new(Self {
            inner,
            entered: Arc::new(Notify::new()),
            release: Arc::new(Notify::new()),
        })
    }

    pub async fn entered(&self) {
        self.entered.notified().await;
    }

    pub fn release(&self) {
        self.release.notify_one();
    }
}

#[async_trait]
impl SpaceBackend for PauseHold {
    fn kind(&self) -> Backend {
        self.inner.kind()
    }

    async fn list(&self) -> Result<Vec<SpaceRuntime>, CoreError> {
        self.inner.list().await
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
        self.entered.notify_one();
        self.release.notified().await;
        self.inner.pause(id).await
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.stop(id).await
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.delete(id).await
    }

    async fn connect(&self, id: SpaceId) -> Result<SpacesdClient, CoreError> {
        self.inner.connect(id).await
    }

    async fn logs(&self, id: SpaceId) -> Result<SpaceLogs, CoreError> {
        self.inner.logs(id).await
    }

    async fn set_host_port(&self, id: SpaceId, port: Option<u16>) -> Result<(), CoreError> {
        self.inner.set_host_port(id, port).await
    }
}

pub async fn start_with_pause_hold() -> (Harness, Arc<PauseHold>) {
    let fake = FakeBackend::new(65_536, 0);
    let dir = TempDir::new().expect("temp dir");
    let clock = Arc::new(ManualClock::new(1_000_000));
    let limits = Limits {
        max_running: 5,
        ..Limits::default()
    };
    let backend = PauseHold::new(fake.clone());
    let hub = Hub::open(
        Arc::clone(&backend) as Arc<dyn SpaceBackend>,
        Store::new(dir.path().join("state.json")),
        limits,
        Arc::clone(&clock) as Arc<dyn Clock>,
    )
    .await
    .expect("open hub");
    let server = RunningServer::start(Arc::clone(&hub))
        .await
        .expect("start server");
    let mock = MockServer::start(MockAuth::default()).await;
    let client = SpacesdClient::connect_url(&mock.url(), None)
        .await
        .expect("connect mock");
    let harness = Harness {
        hub,
        server,
        fake,
        mock,
        client,
        clock,
        dir,
    };
    (harness, backend)
}
