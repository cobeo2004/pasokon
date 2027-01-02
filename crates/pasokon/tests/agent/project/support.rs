#![allow(dead_code)]
//! Shared helpers for the project sync tests.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use cua_spacesd_client::SpacesdClient;
use pasokon_core::{Binding, Guest, Limits, SpaceId};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::fake_desktop::FakeDesktop;
use crate::harness::Harness;
use crate::support::{assert_json, error_body};

pub struct Desk {
    pub harness: Harness,
    pub fake: FakeDesktop,
    pub client: SpacesdClient,
    pub id: SpaceId,
    pub host: PathBuf,
    pub guest: PathBuf,
    pub workspace_id: String,
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

async fn create_space(harness: &Harness, name: &str, workspace_id: &str, host: &Path) -> SpaceId {
    let binding = Binding {
        workspace_id: workspace_id.to_string(),
        name: "Workspace".to_string(),
        path: host.to_string_lossy().into_owned(),
    };
    let (id, handle) = harness
        .hub
        .create(name, Guest::Linux, Some(binding))
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");
    id
}

pub fn fast_timing() {
    pasokon::daemon::set_project_test_limits(pasokon::daemon::ProjectTiming {
        command_each_ms: 500,
        command_all_ms: 1_500,
        ready_ms: 1_500,
        ready_runner_ms: 2_000,
        no_ready_ms: 300,
        watch_ms: 40,
        attach_ms: 300,
        stop_term_ms: 300,
        stop_kill_ms: 200,
        stop_poll_ms: 20,
    });
}

pub fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("free port");
    listener.local_addr().expect("free port addr").port()
}

pub fn http_status(port: u16, path: &str) -> Option<u16> {
    use std::io::{Read as _, Write as _};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .ok()?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut text = String::new();
    stream.read_to_string(&mut text).ok()?;
    text.split_whitespace().nth(1)?.parse().ok()
}

pub async fn setup_with_id(workspace_id: &str) -> Desk {
    let harness = crate::support::start().await;
    let host = harness.dir.path().join("host");
    std::fs::create_dir_all(&host).expect("host dir");
    let host = std::fs::canonicalize(host).expect("canonical host");
    let guest = harness.dir.path().join("guest-workspace");
    std::fs::create_dir_all(&guest).expect("guest root");
    let fake = FakeDesktop::start(guest.clone()).await;
    let client = crate::support::grpc_web::client(&fake.url()).await;
    let id = create_space(&harness, "Desk", workspace_id, &host).await;
    harness.fake.set_client(id, client.clone());
    Desk {
        harness,
        fake,
        client,
        id,
        host,
        guest,
        workspace_id: workspace_id.to_string(),
    }
}

pub async fn setup() -> Desk {
    setup_with_id("ws-1").await
}

impl Desk {
    pub async fn add_space(&self, name: &str, workspace_id: &str) -> (SpaceId, PathBuf) {
        let host = self.harness.dir.path().join(format!("host-{workspace_id}"));
        std::fs::create_dir_all(&host).expect("host dir");
        let host = std::fs::canonicalize(host).expect("canonical host");
        let id = create_space(&self.harness, name, workspace_id, &host).await;
        self.harness.fake.set_client(id, self.client.clone());
        (id, host)
    }

    pub async fn sync(&self) -> crate::http::Response {
        self.harness
            .tool_id("project_sync", self.id, json!({}))
            .await
    }

    pub async fn sync_for(&self, id: SpaceId, agent: &str) -> crate::http::Response {
        self.harness
            .tool(
                "project_sync",
                json!({"id": id.to_string()}),
                json!({"id": agent, "label": "Agent"}),
                json!({}),
            )
            .await
    }

    pub async fn sync_ok(&self) -> Value {
        let response = self.sync().await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        response.json()["result"].clone()
    }

    pub async fn sync_ok_for(&self, id: SpaceId, agent: &str) -> Value {
        let response = self.sync_for(id, agent).await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        response.json()["result"].clone()
    }

    pub async fn tool(&self, name: &str) -> crate::http::Response {
        self.harness.tool_id(name, self.id, json!({})).await
    }

    pub async fn tool_ok(&self, name: &str) -> Value {
        let response = self.tool(name).await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        response.json()["result"].clone()
    }

    pub async fn tool_for(&self, name: &str, agent: &str) -> crate::http::Response {
        self.harness
            .tool(
                name,
                json!({"id": self.id.to_string()}),
                json!({"id": agent, "label": "Agent"}),
                json!({}),
            )
            .await
    }

    pub fn spawn_tool(
        &self,
        name: &'static str,
        agent: &str,
    ) -> tokio::task::JoinHandle<crate::http::Response> {
        let body = json!({
            "space": {"id": self.id.to_string()},
            "agent": {"id": agent, "label": "Agent"},
            "args": {}
        })
        .to_string();
        crate::support::calls::spawn_tool(
            self.harness.port(),
            self.harness.agent_headers(),
            name,
            body,
        )
    }

    pub async fn bare_space(&self, name: &str) -> SpaceId {
        let (id, handle) = self
            .harness
            .hub
            .create(name, Guest::Linux, None)
            .await
            .expect("create starts");
        handle.wait().await.expect("create finishes");
        self.harness.fake.set_client(id, self.client.clone());
        id
    }

    pub fn spawn_sync(&self, agent: &str) -> tokio::task::JoinHandle<crate::http::Response> {
        let body = json!({
            "space": {"id": self.id.to_string()},
            "agent": {"id": agent, "label": "Agent"},
            "args": {}
        })
        .to_string();
        crate::support::calls::spawn_tool(
            self.harness.port(),
            self.harness.agent_headers(),
            "project_sync",
            body,
        )
    }

    pub async fn take(&self) -> crate::http::Response {
        self.harness
            .op(
                "POST",
                &format!("/v1/operator/spaces/{}/take", self.id),
                "{}",
            )
            .await
    }

    pub fn hand_back(&self) {
        let epoch = self
            .harness
            .hub
            .snapshot()
            .spaces
            .into_iter()
            .find(|space| space.id == self.id)
            .expect("space")
            .lease
            .epoch;
        self.harness
            .hub
            .hand_back(self.id, epoch, None)
            .expect("hand back");
    }

    pub fn workspace_json(&self) -> Value {
        json!({
            "id": self.workspace_id,
            "name": "Workspace",
            "path": self.host.to_string_lossy(),
        })
    }

    pub async fn project_run(&self, op: &str, workspace: Value) -> crate::http::Response {
        self.project_run_for(self.id, op, workspace).await
    }

    pub async fn project_run_for(
        &self,
        id: SpaceId,
        op: &str,
        workspace: Value,
    ) -> crate::http::Response {
        let body = json!({"op": op, "workspace": workspace}).to_string();
        self.harness
            .op(
                "POST",
                &format!("/v1/operator/spaces/{id}/project/run"),
                &body,
            )
            .await
    }

    pub async fn project_output(&self) -> crate::http::Response {
        self.project_output_for(self.id).await
    }

    pub async fn project_output_for(&self, id: SpaceId) -> crate::http::Response {
        self.harness
            .op(
                "GET",
                &format!("/v1/operator/spaces/{id}/project/output"),
                "",
            )
            .await
    }

    pub async fn project_view(&self) -> Value {
        self.project_view_for(self.id).await
    }

    pub async fn project_view_for(&self, id: SpaceId) -> Value {
        let response = self.harness.op("GET", "/v1/operator/snapshot", "").await;
        assert_eq!(response.status, 200, "snapshot: {}", response.text());
        response.json()["snapshot"]["spaces"]
            .as_array()
            .and_then(|spaces| {
                spaces
                    .iter()
                    .find(|space| space["id"] == json!(id.to_string()))
            })
            .map_or(Value::Null, |space| space["project"].clone())
    }

    pub fn set_limits(&self, limits: Limits) {
        self.harness.hub.set_limits(limits).expect("limits");
    }

    pub fn host_write(&self, rel: &str, bytes: &[u8]) {
        let path = self.host.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("host parent");
        }
        std::fs::write(path, bytes).expect("host write");
    }

    pub fn host_write_mode(&self, rel: &str, bytes: &[u8], mode: u32) {
        self.host_write(rel, bytes);
        std::fs::set_permissions(self.host.join(rel), std::fs::Permissions::from_mode(mode))
            .expect("host mode");
    }

    pub fn host_remove(&self, rel: &str) {
        let _ = std::fs::remove_file(self.host.join(rel));
    }

    pub fn host_symlink(&self, rel: &str, target: &str) {
        let path = self.host.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("host parent");
        }
        std::os::unix::fs::symlink(target, path).expect("host symlink");
    }

    pub fn guest_path(&self, rel: &str) -> PathBuf {
        self.guest.join(rel)
    }

    pub fn guest_read(&self, rel: &str) -> Vec<u8> {
        std::fs::read(self.guest_path(rel)).expect("guest read")
    }

    pub fn guest_exists(&self, rel: &str) -> bool {
        std::fs::symlink_metadata(self.guest_path(rel)).is_ok()
    }

    pub fn snapshot(&self) -> BTreeMap<String, String> {
        snapshot(&self.guest)
    }

    pub fn synced(&self) -> Value {
        let bytes = std::fs::read(self.guest_path(".pasokon/synced.json")).expect("synced");
        serde_json::from_slice(&bytes).expect("synced json")
    }
}

pub fn snapshot(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(&path).expect("read link");
            out.insert(rel, format!("link:{}", target.to_string_lossy()));
        } else if meta.is_dir() {
            out.insert(rel, "dir".to_string());
            walk(root, &path, out);
        } else {
            let bytes = std::fs::read(&path).unwrap_or_default();
            out.insert(
                rel,
                format!(
                    "file:{:o}:{}",
                    meta.permissions().mode() & 0o777,
                    sha256_hex(&bytes)
                ),
            );
        }
    }
}

pub fn expect_error(response: &crate::http::Response, status: u16, code: &str, message: &str) {
    assert_json(response, status, &error_body(code, message));
}

pub fn expect_sync_failed(response: &crate::http::Response, message: &str) {
    expect_error(response, 500, "sync_failed", message);
}

pub fn workspace_id_source(workspace_id: &str) -> String {
    sha256_hex(workspace_id.as_bytes())
}

pub fn arc_strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

pub fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("mode");
}

pub fn mode_of(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .expect("meta")
        .permissions()
        .mode()
        & 0o777
}
