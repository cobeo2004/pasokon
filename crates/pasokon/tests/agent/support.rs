use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use cua_spacesd_client::testing::{MockAuth, MockServer};
use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Clock, Hub, RunningServer, Store};
use pasokon_core::{Binding, Guest, Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::http;

pub mod browser;
pub mod calls;
pub mod grpc_web;
pub mod proxy;

pub struct ManualClock {
    now: AtomicU64,
}

impl ManualClock {
    pub fn new(start: u64) -> Self {
        Self {
            now: AtomicU64::new(start),
        }
    }

    pub fn advance(&self, delta: u64) {
        self.now.fetch_add(delta, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

pub struct Harness {
    pub hub: Arc<Hub>,
    pub server: RunningServer,
    pub fake: FakeBackend,
    pub mock: MockServer,
    pub client: SpacesdClient,
    pub clock: Arc<ManualClock>,
    pub dir: TempDir,
}

pub async fn start() -> Harness {
    let (fake, dir, clock, hub) = start_hub().await;
    let server = RunningServer::start(Arc::clone(&hub))
        .await
        .expect("start server");
    finish(fake, dir, clock, hub, server).await
}

pub async fn start_with_timeouts(
    request: Duration,
    launch: Duration,
    release: Duration,
) -> Harness {
    start_with_all_timeouts(request, launch, Duration::from_secs(60), release).await
}

pub async fn start_with_all_timeouts(
    request: Duration,
    launch: Duration,
    transfer: Duration,
    release: Duration,
) -> Harness {
    let (fake, dir, clock, hub) = start_hub().await;
    let server = RunningServer::start_with_timeouts_and_transfer(
        Arc::clone(&hub),
        request,
        launch,
        transfer,
        release,
    )
    .await
    .expect("start server");
    finish(fake, dir, clock, hub, server).await
}

async fn start_hub() -> (FakeBackend, TempDir, Arc<ManualClock>, Arc<Hub>) {
    let fake = FakeBackend::new(65_536, 0);
    let dir = TempDir::new().expect("temp dir");
    let clock = Arc::new(ManualClock::new(1_000_000));
    let limits = Limits {
        max_running: 5,
        ..Limits::default()
    };
    let hub = Hub::open(
        Arc::new(fake.clone()) as Arc<dyn SpaceBackend>,
        Store::new(dir.path().join("state.json")),
        limits,
        Arc::clone(&clock) as Arc<dyn Clock>,
    )
    .await
    .expect("open hub");
    (fake, dir, clock, hub)
}

async fn finish(
    fake: FakeBackend,
    dir: TempDir,
    clock: Arc<ManualClock>,
    hub: Arc<Hub>,
    server: RunningServer,
) -> Harness {
    let mock = MockServer::start(MockAuth::default()).await;
    let client = SpacesdClient::connect_url(&mock.url(), None)
        .await
        .expect("connect mock");
    Harness {
        hub,
        server,
        fake,
        mock,
        client,
        clock,
        dir,
    }
}

impl Harness {
    pub fn port(&self) -> u16 {
        self.server.port()
    }

    pub fn agent_headers(&self) -> Vec<(String, String)> {
        http::headers(self.port(), self.server.agent_token())
    }

    pub fn op_headers(&self) -> Vec<(String, String)> {
        http::headers(self.port(), self.server.operator_token())
    }

    pub async fn create_space(&self, name: &str) -> SpaceId {
        let (id, handle) = self
            .hub
            .create(name, Guest::Linux, None)
            .await
            .expect("create starts");
        handle.wait().await.expect("create finishes");
        self.fake.set_client(id, self.client.clone());
        id
    }

    pub async fn create_bound(&self, name: &str, folder: &Path) -> SpaceId {
        let canonical = std::fs::canonicalize(folder).expect("canonical workspace");
        let binding = Binding {
            workspace_id: "ws-1".to_string(),
            name: "Workspace".to_string(),
            path: canonical.to_string_lossy().into_owned(),
        };
        let (id, handle) = self
            .hub
            .create(name, Guest::Linux, Some(binding))
            .await
            .expect("create starts");
        handle.wait().await.expect("create finishes");
        self.fake.set_client(id, self.client.clone());
        id
    }

    pub async fn tool(
        &self,
        name: &str,
        space: Value,
        agent: Value,
        args: Value,
    ) -> http::Response {
        let body = json!({"space": space, "agent": agent, "args": args}).to_string();
        self.request_tool(name, &self.agent_headers(), &body).await
    }

    pub async fn request_tool(
        &self,
        name: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> http::Response {
        http::request(
            self.port(),
            "POST",
            &format!("/v1/agent/tools/{name}"),
            headers,
            body.as_bytes(),
        )
        .await
    }

    pub async fn op(&self, method: &str, target: &str, body: &str) -> http::Response {
        http::request(
            self.port(),
            method,
            target,
            &self.op_headers(),
            body.as_bytes(),
        )
        .await
    }

    pub async fn tool_id(&self, name: &str, id: SpaceId, args: Value) -> http::Response {
        self.tool(
            name,
            json!({"id": id.to_string()}),
            json!({"id": "agent-a", "label": "Agent A"}),
            args,
        )
        .await
    }

    pub fn observed_pointer(&self) -> Vec<String> {
        self.mock
            .state
            .observed
            .pointer
            .lock()
            .expect("pointer lock")
            .clone()
    }

    pub fn observed_keyboard(&self) -> Vec<String> {
        self.mock
            .state
            .observed
            .keyboard
            .lock()
            .expect("keyboard lock")
            .clone()
    }
}

pub fn agent(id: &str, label: &str) -> Value {
    json!({"id": id, "label": label})
}

pub fn error_body(code: &str, message: &str) -> Value {
    json!({"error": {"code": code, "message": message}})
}

pub fn assert_json(response: &http::Response, status: u16, expected: &Value) {
    assert_eq!(response.status, status, "body: {}", response.text());
    assert_eq!(&response.json(), expected, "body: {}", response.text());
}

pub async fn wait_until<T, Fut>(mut check: impl FnMut() -> Fut, timeout: std::time::Duration) -> T
where
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Some(value) = check().await {
            return value;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "condition was not met in time"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}
