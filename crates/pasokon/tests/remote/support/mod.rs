#![allow(dead_code)]
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cua_spacesd_client::testing::{MockAuth, MockServer};
use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Clock, Hub, RunningServer, SpaceStatus, SpaceView, Store};
use pasokon_core::{Binding, Guest, Limits, SpaceId, State};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::http;

pub const TOKEN: &str = "REMOTE_TEST_TOKEN_2f7c9a";

static LIMITS_ONCE: Once = Once::new();

pub fn init_limits() {
    LIMITS_ONCE.call_once(|| {
        pasokon::remote::set_test_limits(1_000, 500, 800, 2_000, 500);
    });
}

pub fn limits() -> Limits {
    Limits {
        max_running: 3,
        ..Limits::default()
    }
}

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

    pub fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

impl Clock for ManualClock {
    fn now(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

pub async fn mock_with_token(token: &str) -> MockServer {
    MockServer::start(MockAuth {
        token: Some(token.to_string()),
        ..Default::default()
    })
    .await
}

pub fn mock_calls(mock: &MockServer) -> u64 {
    mock.state.observed.grpc_requests.load(Ordering::SeqCst)
        + mock.state.observed.grpc_web_requests.load(Ordering::SeqCst)
}

pub struct Harness {
    pub hub: Arc<Hub>,
    pub server: RunningServer,
    pub fake: FakeBackend,
    pub clock: Arc<ManualClock>,
    pub dir: TempDir,
}

impl Harness {
    pub async fn start() -> Self {
        Self::with_limits(limits()).await
    }

    pub async fn with_limits(limits: Limits) -> Self {
        init_limits();
        let fake = FakeBackend::new(65_536, 0);
        let dir = tempfile::tempdir().expect("temp dir");
        let clock = Arc::new(ManualClock::new(1_000_000));
        let hub = Hub::open(
            Arc::new(fake.clone()) as Arc<dyn SpaceBackend>,
            Store::new(dir.path().join("state.json")),
            limits,
            Arc::clone(&clock) as Arc<dyn Clock>,
        )
        .await
        .expect("open hub");
        let server = RunningServer::start(Arc::clone(&hub))
            .await
            .expect("start server");
        Self {
            hub,
            server,
            fake,
            clock,
            dir,
        }
    }

    pub fn port(&self) -> u16 {
        self.server.port()
    }

    pub fn op_headers(&self) -> Vec<(String, String)> {
        http::headers(self.port(), self.server.operator_token())
    }

    pub fn agent_headers(&self) -> Vec<(String, String)> {
        http::headers(self.port(), self.server.agent_token())
    }

    pub fn state_path(&self) -> PathBuf {
        self.dir.path().join("state.json")
    }

    pub fn saved_state(&self) -> Option<State> {
        let text = std::fs::read_to_string(self.state_path()).ok()?;
        State::load(&text).ok()
    }

    pub async fn reopen(&self, limits: Limits) -> Arc<Hub> {
        let fake = FakeBackend::new(65_536, 0);
        Hub::open(
            Arc::new(fake) as Arc<dyn SpaceBackend>,
            Store::new(self.state_path()),
            limits,
            Arc::clone(&self.clock) as Arc<dyn Clock>,
        )
        .await
        .expect("reopen hub")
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

    pub async fn create_docker(&self, name: &str) -> SpaceId {
        let (id, handle) = self
            .hub
            .create(name, Guest::Linux, None)
            .await
            .expect("create starts");
        handle.wait().await.expect("create finishes");
        id
    }

    pub async fn create_remote(&self, name: &str, url: &str, token: &str) -> SpaceId {
        self.create_remote_with(name, None, url, token).await
    }

    pub async fn create_remote_with(
        &self,
        name: &str,
        binding: Option<Binding>,
        url: &str,
        token: &str,
    ) -> SpaceId {
        self.hub
            .create_remote(name, binding, url, token)
            .await
            .expect("create remote")
    }

    pub fn view(&self, id: SpaceId) -> SpaceView {
        self.hub
            .snapshot()
            .spaces
            .into_iter()
            .find(|view| view.id == id)
            .expect("space in snapshot")
    }

    pub fn status(&self, id: SpaceId) -> SpaceStatus {
        self.view(id).status
    }

    pub fn agent_body(id: SpaceId, args: Value) -> String {
        json!({
            "space": {"id": id.to_string()},
            "agent": {"id": "agent-a", "label": "Agent A"},
            "args": args,
        })
        .to_string()
    }

    pub async fn tool(&self, name: &str, id: SpaceId, args: Value) -> http::Response {
        http::request(
            self.port(),
            "POST",
            &format!("/v1/agent/tools/{name}"),
            &self.agent_headers(),
            Self::agent_body(id, args).as_bytes(),
        )
        .await
    }

    pub fn spawn_tool(
        &self,
        name: &'static str,
        id: SpaceId,
        args: Value,
    ) -> tokio::task::JoinHandle<http::Response> {
        let port = self.port();
        let headers = self.agent_headers();
        let body = Self::agent_body(id, args);
        tokio::spawn(async move {
            http::request(
                port,
                "POST",
                &format!("/v1/agent/tools/{name}"),
                &headers,
                body.as_bytes(),
            )
            .await
        })
    }

    pub async fn wait_status(&self, id: SpaceId, want: &SpaceStatus) -> SpaceStatus {
        crate::wait::wait_until(
            || async {
                let status = self.status(id);
                (status == *want).then_some(status)
            },
            Duration::from_secs(5),
        )
        .await
    }
}
