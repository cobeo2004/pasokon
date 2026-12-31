//! A hub, server, fake desktop and small clipboard tool scripts for clipboard tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Clock, Hub, RunningServer, Store};
use pasokon_core::{Guest, Limits, SpaceId};
use tempfile::TempDir;

use crate::http;
use crate::support::front::Front;
use crate::support::harness::ManualClock;

pub(crate) struct ClipboardHarness {
    pub(crate) hub: Arc<Hub>,
    pub(crate) server: RunningServer,
    pub(crate) fake: FakeBackend,
    pub(crate) front: Front,
    pub(crate) client: SpacesdClient,
    pub(crate) dir: TempDir,
    pub(crate) read_tool: PathBuf,
    pub(crate) write_tool: PathBuf,
}

pub(crate) async fn start() -> ClipboardHarness {
    start_with_limit(Duration::from_secs(5)).await
}

pub(crate) async fn start_with_limit(limit: Duration) -> ClipboardHarness {
    let dir = TempDir::new().expect("temp dir");
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).expect("bin folder");
    let read_tool = bin.join("pbpaste");
    let write_tool = bin.join("pbcopy");
    write_script(&read_tool, "exit 1");
    write_script(&write_tool, "exit 1");
    let fake = FakeBackend::new(65_536, 0);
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
    let server = RunningServer::start_with_clipboard(
        Arc::clone(&hub),
        read_tool.clone(),
        write_tool.clone(),
        limit,
    )
    .await
    .expect("start server");
    let front = Front::start().await;
    let client = crate::support::grpc_web::client(&front.url()).await;
    ClipboardHarness {
        hub,
        server,
        fake,
        front,
        client,
        dir,
        read_tool,
        write_tool,
    }
}

impl ClipboardHarness {
    pub(crate) fn port(&self) -> u16 {
        self.server.port()
    }

    pub(crate) fn op_headers(&self) -> Vec<(String, String)> {
        http::headers(self.port(), self.server.operator_token())
    }

    pub(crate) fn agent_headers(&self) -> Vec<(String, String)> {
        http::headers(self.port(), self.server.agent_token())
    }

    pub(crate) async fn op(&self, method: &str, target: &str, body: &str) -> http::Response {
        http::request(
            self.port(),
            method,
            target,
            &self.op_headers(),
            body.as_bytes(),
        )
        .await
    }

    pub(crate) async fn request(
        &self,
        method: &str,
        target: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> http::Response {
        http::request(self.port(), method, target, headers, body.as_bytes()).await
    }

    pub(crate) fn set_read_script(&self, body: &str) {
        write_script(&self.read_tool, body);
    }

    pub(crate) fn set_write_script(&self, body: &str) {
        write_script(&self.write_tool, body);
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub(crate) async fn create_space(&self, name: &str) -> SpaceId {
        let (id, handle) = self
            .hub
            .create(name, Guest::Linux, None)
            .await
            .expect("create starts");
        handle.wait().await.expect("create finishes");
        self.fake.set_client(id, self.client.clone());
        id
    }

    pub(crate) async fn take(&self, id: SpaceId) -> u64 {
        self.hub.take(id).await.expect("take").epoch
    }

    pub(crate) async fn controlled(&self, name: &str) -> (SpaceId, u64) {
        let id = self.create_space(name).await;
        let epoch = self.take(id).await;
        (id, epoch)
    }

    pub(crate) async fn send(&self, id: SpaceId) -> http::Response {
        self.op(
            "POST",
            &format!("/v1/operator/spaces/{id}/clipboard/send"),
            "{}",
        )
        .await
    }

    pub(crate) async fn fetch(&self, id: SpaceId) -> http::Response {
        self.op(
            "POST",
            &format!("/v1/operator/spaces/{id}/clipboard/fetch"),
            "{}",
        )
        .await
    }

    pub(crate) async fn hand_back(&self, id: SpaceId, epoch: u64) -> http::Response {
        self.op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            &serde_json::json!({"epoch": epoch, "note": ""}).to_string(),
        )
        .await
    }
}

pub(crate) fn write_script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).expect("write script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod script");
}

pub(crate) fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

pub(crate) fn assert_error(response: &http::Response, status: u16, code: &str, message: &str) {
    assert_eq!(response.status, status, "body: {}", response.text());
    assert_eq!(response.header("cache-control"), Some("no-store"));
    assert_eq!(
        response.json(),
        serde_json::json!({"error": {"code": code, "message": message}}),
        "body: {}",
        response.text()
    );
}

pub(crate) async fn wait_for_path(path: &Path) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !path.exists() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "{} did not appear",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub(crate) async fn wait_for_file_text(path: &Path, expected: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if fs::read_to_string(path).ok().as_deref() == Some(expected) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{} did not hold the expected text",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
