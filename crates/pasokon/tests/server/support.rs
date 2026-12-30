use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::RunningServer;
use pasokon::daemon::{Clock, Hub, Store};
use pasokon_core::{Guest, Limits, SpaceId};
use serde_json::Value;
use tempfile::TempDir;

use super::http;

pub struct ManualClock {
    now: AtomicU64,
}

impl ManualClock {
    pub fn new(start: u64) -> Self {
        Self {
            now: AtomicU64::new(start),
        }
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
    pub dir: TempDir,
}

pub async fn start_fake() -> (Harness, FakeBackend) {
    let fake = FakeBackend::new(65_536, 0);
    let harness = start_with_backend(Arc::new(fake.clone()), limits(5)).await;
    (harness, fake)
}

pub fn limits(max_running: u32) -> Limits {
    Limits {
        max_running,
        ..Limits::default()
    }
}

fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(1_000_000))
}

pub async fn start() -> Harness {
    let fake = FakeBackend::new(65_536, 0);
    start_with_backend(Arc::new(fake), limits(5)).await
}

pub async fn start_with_backend(backend: Arc<dyn SpaceBackend>, limits: Limits) -> Harness {
    start_with(backend, limits, clock()).await
}

pub async fn start_with(
    backend: Arc<dyn SpaceBackend>,
    limits: Limits,
    clock: Arc<ManualClock>,
) -> Harness {
    let dir = TempDir::new().expect("temp dir");
    let hub = Hub::open(
        backend,
        Store::new(dir.path().join("state.json")),
        limits,
        clock.clone(),
    )
    .await
    .expect("open hub");
    let server = RunningServer::start(hub.clone())
        .await
        .expect("start server");
    Harness { hub, server, dir }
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

    pub async fn request(
        &self,
        method: &str,
        target: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> http::Response {
        http::request(self.port(), method, target, headers, body.as_bytes()).await
    }

    pub async fn op(&self, method: &str, target: &str, body: &str) -> http::Response {
        let headers = self.op_headers();
        self.request(method, target, &headers, body).await
    }
}

pub async fn make_space(harness: &Harness, name: &str) -> SpaceId {
    let (id, handle) = harness
        .hub
        .create(name, Guest::Linux, None)
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");
    id
}

pub fn assert_json(response: &http::Response, status: u16, expected: &Value) {
    assert_eq!(response.status, status, "body: {}", response.text());
    assert_eq!(
        response.header("cache-control"),
        Some("no-store"),
        "body: {}",
        response.text()
    );
    assert_eq!(&response.json(), expected, "body: {}", response.text());
}

pub fn error_body(code: &str, message: &str) -> Value {
    serde_json::json!({"error": {"code": code, "message": message}})
}
pub async fn wait_for<T, Fut>(mut check: impl FnMut() -> Fut, timeout: Duration) -> T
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
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
