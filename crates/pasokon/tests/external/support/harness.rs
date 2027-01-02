//! A hub, daemon server and fake Space behind the external viewer tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cua_spacesd_client::{ConnectOptions, SpacesdClient, pb};
use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Clock, Hub, RunningServer, Store};
use pasokon_core::{Guest, Limits, SpaceId};
use prost::Message as _;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::FakeSpace;
use super::space::{OpenRecord, SpaceState};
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

pub struct Page {
    pub sid: String,
    pub key: String,
    pub fragment: String,
    pub view_only: bool,
    pub clipboard_off: bool,
}

pub struct Harness {
    pub hub: Arc<Hub>,
    pub server: RunningServer,
    pub fake: FakeBackend,
    pub space: FakeSpace,
    pub client: SpacesdClient,
    pub clock: Arc<ManualClock>,
    pub dir: TempDir,
    pub id: SpaceId,
}

pub async fn start() -> Harness {
    start_with_hashes(Some(super::pages::hashes())).await
}

pub async fn start_normal() -> Harness {
    start_with_hashes(None).await
}

async fn start_with_hashes(hashes: Option<[String; 5]>) -> Harness {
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
    let server = match hashes {
        Some(hashes) => RunningServer::start_with_viewer_hashes(Arc::clone(&hub), hashes).await,
        None => RunningServer::start(Arc::clone(&hub)).await,
    }
    .expect("start server");
    let space = FakeSpace::start().await;
    let options = ConnectOptions::parse(&space.url())
        .expect("parse fake url")
        .transport(cua_spacesd_client::transport::TransportPreference::GrpcWeb)
        .probe(false);
    let client = SpacesdClient::connect(options)
        .await
        .expect("connect fake space");
    let (id, handle) = hub
        .create("Desk", Guest::Linux, None)
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");
    fake.set_client(id, client.clone());
    Harness {
        hub,
        server,
        fake,
        space,
        client,
        clock,
        dir,
        id,
    }
}

impl Harness {
    pub async fn start() -> Self {
        start().await
    }

    pub async fn start_normal() -> Self {
        start_normal().await
    }

    pub fn port(&self) -> u16 {
        self.server.port()
    }

    pub fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port())
    }

    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port())
    }

    pub fn state(&self) -> &Arc<SpaceState> {
        &self.space.state
    }

    pub fn base_headers(&self, token: &str) -> Vec<(String, String)> {
        http::headers(self.port(), token)
    }

    pub fn op_headers(&self) -> Vec<(String, String)> {
        self.base_headers(self.server.operator_token())
    }

    pub fn agent_headers(&self) -> Vec<(String, String)> {
        self.base_headers(self.server.agent_token())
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

    pub async fn link(&self, id: SpaceId) -> (String, u64) {
        let response = self
            .op("POST", &format!("/v1/operator/spaces/{id}/external"), "{}")
            .await;
        assert_eq!(response.status, 200, "external: {}", response.text());
        let body = response.json();
        let url = body["url"].as_str().expect("url").to_string();
        let expires_at = body["expiresAt"].as_u64().expect("expiresAt");
        (url, expires_at)
    }

    pub async fn open_link(&self, path: &str) -> http::Response {
        http::request(
            self.port(),
            "GET",
            path,
            &[("Host".to_string(), self.host())],
            b"",
        )
        .await
    }

    pub async fn open_page(&self, id: SpaceId) -> Page {
        let (url, _) = self.link(id).await;
        let prefix = format!("http://127.0.0.1:{}/", self.port());
        let path = url.strip_prefix(&prefix).expect("daemon url").to_string();
        let response = self.open_link(&format!("/{path}")).await;
        assert_eq!(response.status, 303, "open link: {}", response.text());
        let location = response.header("location").expect("location").to_string();
        page_from_location(&location)
    }

    pub async fn open_page_for(&self) -> Page {
        self.open_page(self.id).await
    }

    pub async fn page_get(&self, page: &Page, name: &str) -> http::Response {
        let target = format!("/x/{}/viewer/{}", page.sid, name);
        http::request(
            self.port(),
            "GET",
            &target,
            &[("Host".to_string(), self.host())],
            b"",
        )
        .await
    }

    pub async fn watch(&self, sid: &str) -> http::Response {
        let target = format!("/x/{sid}/watch");
        http::request(
            self.port(),
            "GET",
            &target,
            &[("Host".to_string(), self.host())],
            b"",
        )
        .await
    }

    pub async fn call(
        &self,
        page: &Page,
        call_path: &str,
        body: &[u8],
        extra: &[(&str, &str)],
    ) -> http::Response {
        let target = format!("/x/{}{}", page.sid, call_path);
        let mut headers = vec![
            ("Host".to_string(), self.host()),
            ("Origin".to_string(), self.origin()),
            (
                "x-cua-env-authorization".to_string(),
                format!("Bearer {}", page.key),
            ),
            (
                "content-type".to_string(),
                "application/grpc-web+proto".to_string(),
            ),
        ];
        for (name, value) in extra {
            headers.push((name.to_string(), value.to_string()));
        }
        http::request(self.port(), "POST", &target, &headers, body).await
    }

    pub async fn open_media(&self, page: &Page, policy: pb::SessionPolicy) -> OpenRecord {
        let body = open_media_body(policy);
        let response = self
            .call(page, "/cua.env.v1.StreamService/OpenMedia", &body, &[])
            .await;
        assert_eq!(response.status, 200, "open media: {}", response.text());
        self.space
            .state
            .open_requests()
            .last()
            .cloned()
            .expect("open request recorded")
    }

    pub async fn take(&self, id: SpaceId) -> u64 {
        self.hub.take(id).await.expect("take").epoch
    }

    pub async fn hand_back(&self, id: SpaceId, epoch: u64) -> http::Response {
        self.op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            &json!({"epoch": epoch, "note": ""}).to_string(),
        )
        .await
    }

    pub async fn snapshot_space(&self, id: SpaceId) -> Value {
        let response = self.op("GET", "/v1/operator/snapshot", "").await;
        assert_eq!(response.status, 200, "snapshot: {}", response.text());
        response.json()["snapshot"]["spaces"]
            .as_array()
            .and_then(|spaces| {
                spaces
                    .iter()
                    .find(|s| s["id"].as_str() == Some(&id.to_string()))
            })
            .cloned()
            .expect("space in snapshot")
    }

    pub fn ws_url(&self, page: &Page, query: &str) -> String {
        format!(
            "ws://127.0.0.1:{}/x/{}/media?{}",
            self.port(),
            page.sid,
            query
        )
    }
}

pub fn page_from_location(location: &str) -> Page {
    let (path, fragment) = location.split_once('#').expect("fragment");
    let sid = path
        .strip_prefix("/x/")
        .and_then(|rest| rest.strip_suffix("/viewer/"))
        .expect("sid path")
        .to_string();
    let mut key = String::new();
    let mut view_only = false;
    let mut clipboard_off = false;
    for pair in fragment.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match name {
            "ticket" => key = value.to_string(),
            "view_only" => view_only = value == "1",
            "clipboard" => clipboard_off = value == "0",
            _ => {}
        }
    }
    assert_eq!(sid.len(), 64);
    assert_eq!(key.len(), 64);
    Page {
        sid,
        key,
        fragment: fragment.to_string(),
        view_only,
        clipboard_off,
    }
}

pub fn frame(data: &[u8]) -> Vec<u8> {
    super::space::frame(data, 0)
}

pub fn open_media_body(policy: pb::SessionPolicy) -> Vec<u8> {
    let request = pb::OpenMediaRequest {
        target: Some(pb::MediaTarget {
            target: Some(pb::media_target::Target::DisplayId("primary".into())),
        }),
        codecs: vec![pb::MediaCodec::H264 as i32],
        max_fps: 15,
        max_dimension: 960,
        policy: policy as i32,
        ..Default::default()
    };
    frame(&request.encode_to_vec())
}

pub fn close_media_body(id: &str) -> Vec<u8> {
    let request = pb::CloseMediaRequest {
        media_session_id: id.to_string(),
    };
    frame(&request.encode_to_vec())
}

pub fn set_preferences_body(id: &str) -> Vec<u8> {
    let request = pb::SetPreferencesRequest {
        media_session_id: id.to_string(),
        max_fps: 10,
        ..Default::default()
    };
    frame(&request.encode_to_vec())
}

pub fn request_keyframe_body(id: &str) -> Vec<u8> {
    let request = pb::RequestKeyframeRequest {
        media_session_id: id.to_string(),
    };
    frame(&request.encode_to_vec())
}

pub fn empty_request_body() -> Vec<u8> {
    frame(&[])
}
