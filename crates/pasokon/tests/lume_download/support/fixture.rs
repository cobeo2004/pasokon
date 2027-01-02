#![allow(dead_code)]

//! Small image and gateway fixtures plus a scripted registry backend.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pasokon::backend::lume::download::{FetchError, Progress, Source};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::server::TestServer;
use super::server::{Reply, Request};

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = if crc & 1 == 1 { 0xedb8_8320 } else { 0 };
            crc = (crc >> 1) ^ mask;
        }
    }
    !crc
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// Builds a stored-method ZIP archive with the given entries.
pub fn zip_store(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let name = name.as_bytes();
        put32(&mut out, 0x0403_4b50);
        put16(&mut out, 20);
        put16(&mut out, 0);
        put16(&mut out, 0);
        put16(&mut out, 0);
        put16(&mut out, 0);
        put32(&mut out, crc);
        put32(&mut out, data.len() as u32);
        put32(&mut out, data.len() as u32);
        put16(&mut out, name.len() as u16);
        put16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        put32(&mut central, 0x0201_4b50);
        put16(&mut central, 20);
        put16(&mut central, 20);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, crc);
        put32(&mut central, data.len() as u32);
        put32(&mut central, data.len() as u32);
        put16(&mut central, name.len() as u16);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, 0);
        put32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    put32(&mut out, 0x0605_4b50);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, entries.len() as u16);
    put16(&mut out, entries.len() as u16);
    put32(&mut out, central_size);
    put32(&mut out, central_offset);
    put16(&mut out, 0);
    out
}

pub fn manifest_json(entries: &[(String, u64)]) -> Vec<u8> {
    let layers: Vec<serde_json::Value> = entries
        .iter()
        .map(|(hex, size)| {
            json!({
                "mediaType": "application/vnd.trycua.lume.disk.v1",
                "digest": format!("sha256:{hex}"),
                "size": size,
            })
        })
        .collect();
    serde_json::to_vec(&json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "layers": layers,
    }))
    .expect("manifest JSON")
}

#[derive(Clone)]
pub struct Sample {
    pub layers: BTreeMap<String, Vec<u8>>,
    pub manifest: Vec<u8>,
    pub manifest_hex: String,
    pub package: Vec<u8>,
    pub gateway: Vec<u8>,
}

impl Sample {
    pub fn simple(layer_data: &[&[u8]]) -> Self {
        let mut blobs = BTreeMap::new();
        let mut entries = Vec::new();
        for data in layer_data {
            let hex = sha256_hex(data);
            blobs.insert(hex.clone(), data.to_vec());
            entries.push((hex, data.len() as u64));
        }
        Self::from_entries(entries, blobs)
    }

    pub fn single() -> Self {
        Self::simple(&[b"the one layer"])
    }

    pub fn from_entries(entries: Vec<(String, u64)>, blobs: BTreeMap<String, Vec<u8>>) -> Self {
        let gateway = b"fake-netgw-binary".to_vec();
        let package = zip_store(&[("cua/bin/cua-netgw", &gateway)]);
        let manifest = manifest_json(&entries);
        let manifest_hex = sha256_hex(&manifest);
        Self {
            layers: blobs,
            manifest,
            manifest_hex,
            package,
            gateway,
        }
    }

    pub fn with_package(mut self, package: Vec<u8>, gateway: Vec<u8>) -> Self {
        self.package = package;
        self.gateway = gateway;
        self
    }

    pub fn with_manifest(mut self, manifest: Vec<u8>) -> Self {
        self.manifest_hex = sha256_hex(&manifest);
        self.manifest = manifest;
        self
    }
}

pub fn source_for(port: u16, sample: &Sample) -> Source {
    let mut source = Source::cua();
    source.registry = format!("http://127.0.0.1:{port}");
    source.allow_plain_http = true;
    source.manifest_digest = format!("sha256:{}", sample.manifest_hex);
    source.package_url = format!("http://127.0.0.1:{port}/package.whl");
    source.package_size = sample.package.len() as u64;
    source.package_sha256 = sha256_hex(&sample.package);
    source.gateway_size = sample.gateway.len() as u64;
    source.gateway_sha256 = sha256_hex(&sample.gateway);
    source.free_bytes = Some(1u64 << 50);
    source.limits.retries = [
        Duration::from_millis(5),
        Duration::from_millis(10),
        Duration::from_millis(20),
        Duration::from_millis(40),
        Duration::from_millis(80),
    ];
    source.limits.connect = Duration::from_secs(1);
    source.limits.idle = Duration::from_secs(1);
    source.limits.stall = Duration::from_secs(3);
    source
}

#[derive(Clone, Debug)]
pub enum Action {
    Normal,
    CutAfter(usize),
    Hold,
    HoldAfter(usize),
    IgnoreRange,
    WrongRange,
    TooMany(usize),
    TooFew(usize),
    WrongBody,
    Status(u16),
    Redirect(String),
    Trickle { chunk: usize, delay: Duration },
}

pub struct BackendState {
    pub token_requests: usize,
    pub current_token: Option<String>,
    pub token_expires_in: Option<u64>,
    pub token_status: Option<u16>,
    pub hold_token: bool,
    pub reject_next_auth: usize,
    pub reject_all_auth: bool,
    pub reject_layers_always: BTreeSet<String>,
    pub manifest_script: VecDeque<Action>,
    pub layer_scripts: BTreeMap<String, VecDeque<Action>>,
    pub package_script: VecDeque<Action>,
}

impl Default for BackendState {
    fn default() -> Self {
        Self {
            token_requests: 0,
            current_token: None,
            token_expires_in: Some(300),
            token_status: None,
            hold_token: false,
            reject_next_auth: 0,
            reject_all_auth: false,
            reject_layers_always: BTreeSet::new(),
            manifest_script: VecDeque::new(),
            layer_scripts: BTreeMap::new(),
            package_script: VecDeque::new(),
        }
    }
}

#[derive(Clone)]
pub struct Backend {
    data: Arc<Sample>,
    state: Arc<Mutex<BackendState>>,
}

impl Backend {
    pub fn new(sample: Sample) -> Self {
        Self {
            data: Arc::new(sample),
            state: Arc::new(Mutex::new(BackendState::default())),
        }
    }

    pub fn sample(&self) -> &Sample {
        &self.data
    }

    pub fn source(&self, port: u16) -> Source {
        source_for(port, &self.data)
    }

    pub fn with_state<R>(&self, run: impl FnOnce(&mut BackendState) -> R) -> R {
        let mut guard = self.state.lock().expect("backend state");
        run(&mut guard)
    }

    pub fn push_manifest(&self, action: Action) {
        self.with_state(|state| state.manifest_script.push_back(action));
    }

    pub fn push_layer(&self, hex: &str, action: Action) {
        self.with_state(|state| {
            state
                .layer_scripts
                .entry(hex.to_string())
                .or_default()
                .push_back(action);
        });
    }

    pub fn push_package(&self, action: Action) {
        self.with_state(|state| state.package_script.push_back(action));
    }

    pub fn handle(&self, request: &Request) -> Reply {
        if request.path == "/token" {
            return self.token_reply();
        }
        if request.path.starts_with("/v2/") {
            let gate = self.with_state(|state| {
                if state.reject_all_auth {
                    return Some(Reply::full(401, Vec::new()));
                }
                if state.reject_next_auth > 0 {
                    state.reject_next_auth -= 1;
                    return Some(Reply::full(401, Vec::new()));
                }
                match request.authorization() {
                    Some(value) if value.starts_with("Bearer ") && value.len() > 7 => None,
                    _ => Some(Reply::full(401, Vec::new())),
                }
            });
            if let Some(reply) = gate {
                return reply;
            }
            if request.path.contains("/manifests/") {
                let action = self.next_action_manifest();
                return apply_action(action, request, &self.data.manifest);
            }
            if let Some((_, hex)) = request.path.split_once("/blobs/sha256:") {
                if self.with_state(|state| state.reject_layers_always.contains(hex)) {
                    return Reply::full(401, Vec::new());
                }
                let action = self.next_action_layer(hex);
                return match self.data.layers.get(hex) {
                    Some(data) => apply_action(action, request, data),
                    None => Reply::full(404, Vec::new()),
                };
            }
            return Reply::full(404, Vec::new());
        }
        if request.path == "/package.whl" {
            let action =
                self.with_state(|state| state.package_script.pop_front().unwrap_or(Action::Normal));
            return apply_action(action, request, &self.data.package);
        }
        Reply::full(404, Vec::new())
    }

    fn token_reply(&self) -> Reply {
        let mut guard = self.state.lock().expect("backend state");
        guard.token_requests += 1;
        if let Some(status) = guard.token_status {
            return Reply::full(status, Vec::new());
        }
        if guard.hold_token {
            return Reply::Hold;
        }
        let token = format!("token-{}", guard.token_requests);
        guard.current_token = Some(token.clone());
        let mut body = json!({ "token": token });
        if let Some(seconds) = guard.token_expires_in {
            body["expires_in"] = json!(seconds);
        }
        Reply::Full {
            status: 200,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: serde_json::to_vec(&body).expect("token JSON"),
        }
    }

    fn next_action_manifest(&self) -> Action {
        self.with_state(|state| match state.manifest_script.front() {
            Some(Action::Hold) => Action::Hold,
            _ => state.manifest_script.pop_front().unwrap_or(Action::Normal),
        })
    }

    fn next_action_layer(&self, hex: &str) -> Action {
        self.with_state(|state| {
            let Some(script) = state.layer_scripts.get_mut(hex) else {
                return Action::Normal;
            };
            match script.front() {
                Some(Action::Hold) => Action::Hold,
                _ => script.pop_front().unwrap_or(Action::Normal),
            }
        })
    }
}

fn apply_action(action: Action, request: &Request, data: &[u8]) -> Reply {
    match action {
        Action::Normal => range_normal(request, data),
        Action::CutAfter(count) => {
            let (status, headers, body) = cut_parts(request, data, count);
            Reply::Cut {
                status,
                headers,
                body,
            }
        }
        Action::Hold => Reply::Hold,
        Action::HoldAfter(count) => {
            let (status, headers, body) = cut_parts(request, data, count);
            Reply::HoldAfter {
                status,
                headers,
                body,
            }
        }
        Action::IgnoreRange => Reply::Full {
            status: 200,
            headers: vec![("Content-Length".to_string(), data.len().to_string())],
            body: data.to_vec(),
        },
        Action::WrongRange => {
            let start = request
                .range_start()
                .map(|value| value.min(data.len() as u64) as usize)
                .unwrap_or(0);
            if start >= data.len() {
                return range_normal(request, data);
            }
            let body = data[start..].to_vec();
            let headers = vec![
                (
                    "Content-Range".to_string(),
                    format!(
                        "bytes {}-{}/{}",
                        start.saturating_add(1),
                        data.len().saturating_sub(1),
                        data.len()
                    ),
                ),
                ("Content-Length".to_string(), body.len().to_string()),
            ];
            Reply::Full {
                status: 206,
                headers,
                body,
            }
        }
        Action::TooMany(extra) => {
            let mut body = data.to_vec();
            body.extend(std::iter::repeat_n(b'X', extra));
            Reply::Full {
                status: 200,
                headers: vec![("Content-Length".to_string(), body.len().to_string())],
                body,
            }
        }
        Action::TooFew(count) => {
            let start = request
                .range_start()
                .map(|value| value.min(data.len() as u64) as usize)
                .unwrap_or(0);
            if start >= data.len() {
                return range_normal(request, data);
            }
            let remaining = &data[start..];
            let take = count.min(remaining.len());
            let body = remaining[..take].to_vec();
            let status = if start > 0 { 206 } else { 200 };
            let mut headers = vec![("Content-Length".to_string(), body.len().to_string())];
            if status == 206 {
                headers.push((
                    "Content-Range".to_string(),
                    format!(
                        "bytes {}-{}/{}",
                        start,
                        start.saturating_add(take.saturating_sub(1)),
                        data.len()
                    ),
                ));
            }
            Reply::Full {
                status,
                headers,
                body,
            }
        }
        Action::WrongBody => {
            let start = request
                .range_start()
                .map(|value| value.min(data.len() as u64) as usize)
                .unwrap_or(0);
            let mut changed = data.to_vec();
            if let Some(byte) = changed.get_mut(start) {
                *byte ^= 0xff;
            }
            range_normal(request, &changed)
        }
        Action::Status(code) => Reply::full(code, Vec::new()),
        Action::Redirect(location) => Reply::redirect(&location),
        Action::Trickle { chunk, delay } => Reply::Trickle {
            status: 200,
            headers: vec![("Content-Length".to_string(), data.len().to_string())],
            body: data.to_vec(),
            chunk,
            delay,
        },
    }
}

fn cut_parts(
    request: &Request,
    data: &[u8],
    count: usize,
) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let start = request
        .range_start()
        .map(|value| value.min(data.len() as u64) as usize)
        .unwrap_or(0);
    let remaining = &data[start..];
    let take = count.min(remaining.len());
    let mut headers = vec![("Content-Length".to_string(), remaining.len().to_string())];
    let status = if start > 0 {
        headers.push((
            "Content-Range".to_string(),
            format!(
                "bytes {}-{}/{}",
                start,
                data.len().saturating_sub(1),
                data.len()
            ),
        ));
        206
    } else {
        200
    };
    (status, headers, remaining[..take].to_vec())
}

pub fn range_normal(request: &Request, data: &[u8]) -> Reply {
    let len = data.len();
    if let Some(start) = request.range_start() {
        let Ok(start) = usize::try_from(start) else {
            return Reply::full(416, Vec::new());
        };
        if start >= len {
            return Reply::Full {
                status: 416,
                headers: vec![
                    ("Content-Range".to_string(), format!("bytes */{len}")),
                    ("Content-Length".to_string(), "0".to_string()),
                ],
                body: Vec::new(),
            };
        }
        let body = data[start..].to_vec();
        return Reply::Full {
            status: 206,
            headers: vec![
                (
                    "Content-Range".to_string(),
                    format!("bytes {start}-{}/{}", len.saturating_sub(1), len),
                ),
                ("Content-Length".to_string(), body.len().to_string()),
            ],
            body,
        };
    }
    Reply::Full {
        status: 200,
        headers: vec![("Content-Length".to_string(), len.to_string())],
        body: data.to_vec(),
    }
}

pub fn layer_path(home: &Path, sample: &Sample, hex: &str) -> PathBuf {
    home.join("lume-vms")
        .join("cache")
        .join("ghcr")
        .join("trycua")
        .join(format!("sha256_{}", sample.manifest_hex))
        .join(format!("sha256_{hex}"))
}

pub fn part_path(home: &Path, hex: &str) -> PathBuf {
    home.join("lume-download").join(format!("{hex}.part"))
}

pub fn manifest_path(home: &Path) -> PathBuf {
    home.join("lume-download").join("manifest.json")
}

pub fn gateway_path(home: &Path) -> PathBuf {
    home.join("bin").join("cua-netgw")
}

pub async fn wait_until(mut check: impl FnMut() -> bool) {
    for _ in 0..400 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("condition was not met");
}

pub fn no_progress(_: Progress) {}

pub fn expect_error(result: Result<(), FetchError>, label: &str) -> FetchError {
    match result {
        Err(error) => error,
        Ok(()) => panic!("{label} should have failed"),
    }
}

pub async fn start_backend(sample: Sample) -> (Backend, TestServer) {
    let backend = Backend::new(sample);
    let server = {
        let backend = backend.clone();
        TestServer::start(move |request| backend.handle(request)).await
    };
    (backend, server)
}

pub struct ProgressLog {
    events: Mutex<Vec<(Instant, Progress)>>,
}

impl ProgressLog {
    pub fn new() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
        }
    }

    pub fn callback(&self) -> impl Fn(Progress) + Send + Sync + '_ {
        move |progress| {
            if let Ok(mut guard) = self.events.lock() {
                guard.push((Instant::now(), progress));
            }
        }
    }

    pub fn events(&self) -> Vec<(Instant, Progress)> {
        self.events
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

pub fn blob_requests(server: &TestServer, hex: &str) -> Vec<Request> {
    let path = format!("/v2/trycua/macos/blobs/sha256:{hex}");
    server
        .requests()
        .into_iter()
        .filter(|request| request.path == path)
        .collect()
}

pub fn package_requests(server: &TestServer) -> Vec<Request> {
    server
        .requests()
        .into_iter()
        .filter(|request| request.path == "/package.whl")
        .collect()
}

pub fn manifest_requests(server: &TestServer) -> Vec<Request> {
    server
        .requests()
        .into_iter()
        .filter(|request| request.path.contains("/manifests/"))
        .collect()
}
