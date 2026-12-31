//! A hub, server and fake spacesd front for viewer tests.
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Clock, Hub, RunningServer, Store};
use pasokon_core::{Guest, Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::front::Front;
use crate::http;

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
    pub front: Front,
    pub client: SpacesdClient,
    pub clock: Arc<ManualClock>,
    pub dir: TempDir,
}

pub async fn start() -> Harness {
    start_inner(None).await
}

pub async fn start_with_request_timeout(request: Duration) -> Harness {
    start_inner(Some(request)).await
}

async fn start_inner(request: Option<Duration>) -> Harness {
    let fake = FakeBackend::new(65_536, 0);
    let dir = TempDir::new().expect("temp dir");
    let clock = Arc::new(ManualClock::new(1_000_000));
    let hub = Hub::open(
        Arc::new(fake.clone()) as Arc<dyn SpaceBackend>,
        Store::new(dir.path().join("state.json")),
        Limits {
            max_running: 5,
            ..Limits::default()
        },
        Arc::clone(&clock) as Arc<dyn Clock>,
    )
    .await
    .expect("open hub");
    let server = match request {
        Some(request) => RunningServer::start_with_timeouts(
            Arc::clone(&hub),
            request,
            Duration::from_secs(1),
            Duration::from_millis(200),
        )
        .await
        .expect("start server"),
        None => RunningServer::start(Arc::clone(&hub))
            .await
            .expect("start server"),
    };
    let front = Front::start().await;
    let client = super::grpc_web::client(&front.url()).await;
    Harness {
        hub,
        server,
        fake,
        front,
        client,
        clock,
        dir,
    }
}

impl Harness {
    pub fn port(&self) -> u16 {
        self.server.port()
    }

    pub fn op_headers(&self) -> Vec<(String, String)> {
        http::headers(self.port(), self.server.operator_token())
    }

    pub fn agent_headers(&self) -> Vec<(String, String)> {
        http::headers(self.port(), self.server.agent_token())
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
        let body = json!({
            "space": {"id": id.to_string()},
            "agent": {"id": "agent-a", "label": "Agent A"},
            "args": args,
        });
        http::request(
            self.port(),
            "POST",
            &format!("/v1/agent/tools/{name}"),
            &self.agent_headers(),
            body.to_string().as_bytes(),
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
        let body = json!({
            "space": {"id": id.to_string()},
            "agent": {"id": "agent-a", "label": "Agent A"},
            "args": args,
        })
        .to_string();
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

    pub async fn take(&self, id: SpaceId) -> u64 {
        self.hub.take(id).await.expect("take").epoch
    }

    pub async fn open(
        &self,
        id: SpaceId,
        profile: &str,
        codecs: &[&str],
    ) -> super::stream::OpenResult {
        let body = json!({"profile": profile, "codecs": codecs}).to_string();
        super::stream::open_viewer(
            self.port(),
            &self.op_headers(),
            &format!("/v1/operator/spaces/{id}/viewer"),
            body.as_bytes(),
        )
        .await
    }

    pub async fn input(&self, viewer_id: &str, epoch: u64, events: Value) -> http::Response {
        let body = json!({"epoch": epoch, "events": events}).to_string();
        self.op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/input"),
            &body,
        )
        .await
    }

    pub async fn hand_back(&self, id: SpaceId, epoch: u64) -> http::Response {
        self.op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            &json!({"epoch": epoch, "note": ""}).to_string(),
        )
        .await
    }
}
