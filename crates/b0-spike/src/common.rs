use std::collections::BTreeSet;
use std::env;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cua_sdk::{Cua, CuaConfig, CuaError, SpaceCreateOptions, SpaceInfo};
use futures_util::SinkExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

pub const IMAGE_DIGEST: &str = "ghcr.io/trycua/linux:24.04@sha256:ba25cc7555f4d8e84f4df46244ff50ed376c83de27bed8eeec04a586af7ade26";
pub const IMAGE_TAG: &str = "ghcr.io/trycua/linux:24.04";

pub fn cua_home() -> PathBuf {
    PathBuf::from(env::var("CUA_HOME").expect("CUA_HOME must be set"))
}

pub fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

pub fn open_cua() -> Result<Arc<Cua>, CuaError> {
    let home = cua_home();
    Cua::embedded(CuaConfig {
        state_dir: Some(home.join("sandboxes").to_string_lossy().into_owned()),
        spaces_home: Some(home.to_string_lossy().into_owned()),
        ..Default::default()
    })
}

pub fn create_options(
    name: &str,
    image: &str,
    labels: std::collections::HashMap<String, String>,
) -> SpaceCreateOptions {
    SpaceCreateOptions {
        image: Some(image.to_string()),
        on: Some("local".into()),
        kind: Some("container".into()),
        runtime: Some("runc".into()),
        name: Some(name.to_string()),
        cpus: Some(2),
        memory_mb: Some(2048),
        disk_gb: None,
        timeout_ms: Some(600_000),
        wait: Some(true),
        reuse: false,
        command: None,
        env: std::collections::HashMap::new(),
        services: std::collections::HashMap::new(),
        spacesd: None,
        gpu: None,
        create_id: None,
        durable: false,
        profile: None,
        headless: None,
        forkable: None,
        files: None,
        build: None,
        volumes: vec![],
        network: None,
        labels,
        egress: None,
        network_settings: None,
        parent: None,
        widen: None,
        instance_type: None,
        region: None,
        children: None,
    }
}

pub async fn find_space(spaces: &cua_sdk::Spaces, name: &str) -> Option<SpaceInfo> {
    spaces
        .list()
        .await
        .ok()?
        .into_iter()
        .find(|s| s.name == name)
}

pub struct CreateOutcome {
    pub info: SpaceInfo,
    pub digest_error: Option<String>,
}

pub async fn create_space(
    spaces: &cua_sdk::Spaces,
    name: &str,
    labels: std::collections::HashMap<String, String>,
) -> Result<CreateOutcome, CuaError> {
    match spaces
        .create(create_options(name, IMAGE_DIGEST, labels.clone()))
        .await
    {
        Ok(r) => {
            let info = r
                .space
                .ok_or_else(|| CuaError::Internal("create returned no space".into()))?;
            Ok(CreateOutcome {
                info,
                digest_error: None,
            })
        }
        Err(first) => {
            let err_text = first.to_string();
            let r = spaces
                .create(create_options(name, IMAGE_TAG, labels))
                .await?;
            let info = r
                .space
                .ok_or_else(|| CuaError::Internal("create returned no space".into()))?;
            Ok(CreateOutcome {
                info,
                digest_error: Some(err_text),
            })
        }
    }
}

pub async fn delete_space(spaces: &cua_sdk::Spaces, id: &str) {
    if let Ok(info) = spaces.resolve(id.to_string()).await
        && info.power_state != "stopped"
    {
        let _ = spaces.stop(id.to_string()).await;
    }
    match spaces.delete(id.to_string()).await {
        Ok(msg) => println!("deleted {id}: {msg}"),
        Err(e) => eprintln!("delete {id} failed: {e}"),
    }
}

pub fn sh(cmd: &str) -> (i32, String, String) {
    let out = Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .output()
        .expect("run sh");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

pub fn host_tag(home: &str) -> String {
    let as_bytes = home.as_bytes();
    // SHA-256 via shasum so the spike adds no crypto dependency.
    let out = Command::new("sh")
        .arg("-c")
        .arg("printf %s \"$1\" | shasum -a 256 | cut -c1-12")
        .arg("sh")
        .arg(home)
        .output()
        .expect("shasum");
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(!as_bytes.is_empty());
    s
}

pub fn docker_container_id(home_tag: &str, hint: &str) -> Option<String> {
    let (code, out, _) = sh(&format!(
        "docker ps -a --filter label=ai.cua.home={home_tag} --format '{{{{.ID}}}}\t{{{{.Names}}}}'"
    ));
    if code != 0 {
        return None;
    }
    let rows: Vec<(String, String)> = out
        .lines()
        .filter_map(|l| {
            l.split_once('\t')
                .map(|(a, b)| (a.to_string(), b.to_string()))
        })
        .collect();
    if rows.len() == 1 {
        return Some(rows[0].0.clone());
    }
    rows.iter()
        .find(|(_, name)| {
            name.to_ascii_lowercase()
                .contains(&hint.to_ascii_lowercase())
        })
        .map(|(id, _)| id.clone())
        .or_else(|| rows.first().map(|(id, _)| id.clone()))
}

pub fn docker_inspect_json(container: &str) -> Result<Value, String> {
    let (code, out, err) = sh(&format!("docker inspect {container}"));
    if code != 0 {
        return Err(format!("docker inspect failed: {err}"));
    }
    let mut v: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    Ok(v.as_array_mut()
        .and_then(|a| a.pop())
        .unwrap_or(Value::Null))
}

pub fn docker_stats_mem(container: &str) -> String {
    let (code, out, err) = sh(&format!(
        "docker stats --no-stream --format '{{{{.MemUsage}}}}' {container}"
    ));
    if code != 0 {
        format!("error: {}", err.trim())
    } else {
        out.trim().to_string()
    }
}

pub fn endpoint_host_port(endpoint: &str) -> (String, u16) {
    let s = endpoint.trim().trim_end_matches('/');
    let s = s
        .strip_prefix("http://")
        .or_else(|| s.strip_prefix("https://"))
        .unwrap_or(s);
    let (host, port) = s.rsplit_once(':').unwrap_or((s, "3211"));
    (
        host.trim_matches(['[', ']']).to_string(),
        port.parse().unwrap_or(3211),
    )
}

// ---------------------------------------------------------------- HTTP client

pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn decode_chunked(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(pos) = data.windows(2).position(|w| w == b"\r\n") {
        let line = String::from_utf8_lossy(&data[..pos]);
        let size_hex = line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        data = &data[pos + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            out.extend_from_slice(data);
            break;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    out
}

pub async fn http_request(
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> std::io::Result<HttpResponse> {
    let mut stream = TcpStream::connect(addr).await?;
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    let mut has_content_length = false;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("host")
            || k.eq_ignore_ascii_case("connection")
            || k.eq_ignore_ascii_case("content-length")
        {
            continue;
        }
        if k.eq_ignore_ascii_case("content-length") {
            has_content_length = true;
        }
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !has_content_length {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;
    stream.write_all(body).await?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;
    let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "no HTTP header terminator",
        ));
    };
    let head = String::from_utf8_lossy(&raw[..hdr_end]);
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let mut hdrs = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            hdrs.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let mut body = raw[hdr_end + 4..].to_vec();
    if hdrs.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked")
    }) {
        body = decode_chunked(&body);
    }
    Ok(HttpResponse {
        status,
        headers: hdrs,
        body,
    })
}

pub struct GrpcWebResponse {
    pub http_status: u16,
    pub grpc_status: Option<String>,
    pub grpc_message: Option<String>,
    pub message: Option<Vec<u8>>,
}

pub fn grpc_web_frame(msg: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + msg.len());
    out.push(0u8);
    out.extend_from_slice(&(msg.len() as u32).to_be_bytes());
    out.extend_from_slice(msg);
    out
}

pub async fn grpc_web_call(
    addr: &str,
    path: &str,
    ticket: Option<&str>,
    msg: &[u8],
) -> std::io::Result<GrpcWebResponse> {
    let body = grpc_web_frame(msg);
    let mut headers: Vec<(&str, &str)> = vec![
        ("content-type", "application/grpc-web+proto"),
        ("accept", "application/grpc-web+proto"),
        ("x-grpc-web", "1"),
    ];
    let auth;
    if let Some(t) = ticket {
        auth = format!("Bearer {t}");
        headers.push(("x-cua-env-authorization", &auth));
    }
    let resp = http_request(addr, "POST", path, &headers, &body).await?;
    let mut grpc_status = resp.header("grpc-status").map(str::to_string);
    let mut grpc_message = resp.header("grpc-message").map(str::to_string);
    let mut message = None;
    let mut i = 0usize;
    while i + 5 <= resp.body.len() {
        let flag = resp.body[i];
        let len = u32::from_be_bytes([
            resp.body[i + 1],
            resp.body[i + 2],
            resp.body[i + 3],
            resp.body[i + 4],
        ]) as usize;
        if i + 5 + len > resp.body.len() {
            break;
        }
        let data = &resp.body[i + 5..i + 5 + len];
        if flag & 0x80 != 0 {
            let text = String::from_utf8_lossy(data);
            for line in text.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let k = k.trim().to_ascii_lowercase();
                    let v = v.trim().to_string();
                    if k == "grpc-status" {
                        grpc_status = Some(v);
                    } else if k == "grpc-message" {
                        grpc_message = Some(v);
                    }
                }
            }
        } else if message.is_none() {
            message = Some(data.to_vec());
        }
        i += 5 + len;
    }
    Ok(GrpcWebResponse {
        http_status: resp.status,
        grpc_status,
        grpc_message,
        message,
    })
}

// ---------------------------------------------------------------- media wire

pub struct VideoFrame {
    pub keyframe: bool,
    pub size: usize,
    pub width: u32,
    pub height: u32,
    pub payload: Vec<u8>,
}

pub fn parse_binary_video(bytes: &[u8]) -> Result<VideoFrame, String> {
    if bytes.len() < 8 {
        return Err("binary packet shorter than 8 bytes".into());
    }
    let header_len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let payload_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if header_len > 1024 * 1024 || payload_len > 64 * 1024 * 1024 {
        return Err(format!(
            "bad lengths header={header_len} payload={payload_len}"
        ));
    }
    if bytes.len() < 8 + header_len + payload_len {
        return Err(format!(
            "short packet: have {} need {}",
            bytes.len(),
            8 + header_len + payload_len
        ));
    }
    let header: Value = serde_json::from_slice(&bytes[8..8 + header_len])
        .map_err(|e| format!("header json: {e}"))?;
    if header.get("direction").and_then(Value::as_str) != Some("video") {
        return Err(format!(
            "not video: {}",
            header.get("direction").unwrap_or(&Value::Null)
        ));
    }
    let msg = header.get("message").cloned().unwrap_or(Value::Null);
    Ok(VideoFrame {
        keyframe: msg
            .get("keyframe")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        size: payload_len,
        width: msg.get("width_px").and_then(Value::as_u64).unwrap_or(0) as u32,
        height: msg.get("height_px").and_then(Value::as_u64).unwrap_or(0) as u32,
        payload: bytes[8 + header_len..8 + header_len + payload_len].to_vec(),
    })
}

pub type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

pub async fn ws_connect(host_port: &str, ws_path: &str) -> Result<WsStream, String> {
    let path = if ws_path.starts_with('/') {
        ws_path.to_string()
    } else {
        format!("/{ws_path}")
    };
    let url = format!("ws://{host_port}{path}");
    let (ws, _) = tokio_tungstenite::connect_async(url)
        .await
        .map_err(|e| format!("websocket connect: {e}"))?;
    Ok(ws)
}

pub async fn ws_send_json(ws: &mut WsStream, v: &Value) -> Result<(), String> {
    ws.send(Message::Text(v.to_string().into()))
        .await
        .map_err(|e| format!("ws send: {e}"))
}

// ---------------------------------------------------------------- driver calls

pub async fn driver_call(
    raw: &cua_spacesd_client::SpacesdClient,
    tool: &str,
    args: Value,
) -> Result<(Value, String), String> {
    let resp = raw
        .driver()
        .call_tool(cua_spacesd_client::pb::CallToolRequest {
            name: tool.to_string(),
            arguments_json: args.to_string(),
            timeout: None,
        })
        .await
        .map_err(|s| format!("gRPC error {:?}: {}", s.code(), s.message()))?
        .into_inner();
    let text = resp
        .content
        .iter()
        .filter_map(|c| match &c.content {
            Some(cua_spacesd_client::pb::tool_content::Content::Text(t)) => Some(t.clone()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    if resp.is_error {
        return Err(if !resp.structured_json.trim().is_empty() {
            resp.structured_json
        } else {
            text
        });
    }
    let value = if !resp.structured_json.trim().is_empty() {
        serde_json::from_str::<Value>(&resp.structured_json)
            .map_err(|e| format!("structured json: {e}"))?
    } else {
        serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({"text": text}))
    };
    Ok((value, text))
}

// ---------------------------------------------------------------- telemetry sampler

struct Sample {
    at: SystemTime,
    remotes: Vec<String>,
}

pub struct LsofSampler {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<Vec<Sample>>>,
    started: Instant,
    pid: u32,
}

fn remote_of_lsof_line(line: &str) -> Option<String> {
    let name = line
        .split_whitespace()
        .find(|tok| tok.contains("->"))?
        .to_string();
    let (_, remote) = name.split_once("->")?;
    let remote = remote.trim().to_string();
    Some(remote)
}

fn is_loopback(remote: &str) -> bool {
    let host = if remote.starts_with('[') {
        remote
            .strip_prefix('[')
            .and_then(|r| r.split_once(']'))
            .map(|(h, _)| h)
            .unwrap_or("")
    } else {
        remote.rsplit_once(':').map(|(h, _)| h).unwrap_or(remote)
    };
    host == "localhost"
        || host == "::1"
        || host == "127.0.0.1"
        || host.starts_with("127.")
        || host == "::ffff:127.0.0.1"
}

impl LsofSampler {
    pub fn start(tag: &str) -> Self {
        let pid = std::process::id();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let tag = tag.to_string();
        let started = Instant::now();
        let handle = std::thread::spawn(move || {
            let mut samples = Vec::new();
            let mut next = Instant::now();
            let lsof_dir = cua_home().join("lsof");
            let _ = std::fs::create_dir_all(&lsof_dir);
            let mut raw_log = String::new();
            while !stop2.load(Ordering::Relaxed) {
                let launched = SystemTime::now();
                let out = Command::new("lsof")
                    .args(["-nP", "-i", "-a", "-p", &pid.to_string()])
                    .output();
                let mut remotes = Vec::new();
                match out {
                    Ok(o) => {
                        let text = String::from_utf8_lossy(&o.stdout);
                        raw_log.push_str(&format!("--- {}\n{text}", format_unix_ms(launched)));
                        for line in text.lines().skip(1) {
                            if let Some(remote) = remote_of_lsof_line(line) {
                                remotes.push(remote);
                            }
                        }
                    }
                    Err(e) => raw_log.push_str(&format!("lsof error: {e}\n")),
                }
                samples.push(Sample {
                    at: launched,
                    remotes,
                });
                next += Duration::from_millis(100);
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else {
                    next = now;
                }
            }
            let _ = std::fs::write(lsof_dir.join(format!("{tag}.lsof.log")), raw_log);
            samples
        });
        Self {
            stop,
            handle: Some(handle),
            started,
            pid,
        }
    }

    pub fn stop(mut self, tag: &str) -> LsofSummary {
        self.stop.store(true, Ordering::Relaxed);
        let samples = self
            .handle
            .take()
            .map(|h| h.join().unwrap_or_default())
            .unwrap_or_default();
        let duration = self.started.elapsed();
        let mut non_loopback = BTreeSet::new();
        let mut all_remotes = BTreeSet::new();
        let mut intervals_ms = Vec::new();
        let mut prev: Option<SystemTime> = None;
        for s in &samples {
            if let Some(p) = prev {
                let d = s.at.duration_since(p).unwrap_or_default();
                intervals_ms.push(d.as_secs_f64() * 1000.0);
            }
            prev = Some(s.at);
            for r in &s.remotes {
                all_remotes.insert(r.clone());
                if !is_loopback(r) {
                    non_loopback.insert(r.clone());
                }
            }
        }
        let summary = LsofSummary {
            tag: tag.to_string(),
            pid: self.pid,
            samples: samples.len(),
            seconds: duration.as_secs_f64(),
            rate: samples.len() as f64 / duration.as_secs_f64().max(0.001),
            min_interval_ms: intervals_ms.iter().cloned().fold(f64::INFINITY, f64::min),
            max_interval_ms: intervals_ms.iter().cloned().fold(0.0, f64::max),
            all_remotes: all_remotes.into_iter().collect(),
            non_loopback_remotes: non_loopback.into_iter().collect(),
        };
        let json = json!({
            "tag": summary.tag,
            "pid": summary.pid,
            "samples": summary.samples,
            "seconds": summary.seconds,
            "rate": summary.rate,
            "min_interval_ms": if summary.min_interval_ms.is_finite() { Some(summary.min_interval_ms) } else { None },
            "max_interval_ms": summary.max_interval_ms,
            "all_remotes": summary.all_remotes,
            "non_loopback_remotes": summary.non_loopback_remotes,
        });
        let _ = std::fs::create_dir_all(cua_home().join("lsof"));
        let _ = std::fs::write(
            cua_home().join("lsof").join(format!("{tag}.json")),
            serde_json::to_string_pretty(&json).unwrap_or_default(),
        );
        summary
    }
}

fn format_unix_ms(t: SystemTime) -> String {
    t.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

pub struct LsofSummary {
    pub tag: String,
    pub pid: u32,
    pub samples: usize,
    pub seconds: f64,
    pub rate: f64,
    pub min_interval_ms: f64,
    pub max_interval_ms: f64,
    pub all_remotes: Vec<String>,
    pub non_loopback_remotes: Vec<String>,
}

impl LsofSummary {
    pub fn print(&self) {
        println!(
            "lsof[{}]: pid={} samples={} over {:.1}s rate={:.1}/s interval_ms(min/avg/max)={:.1}/{:.1}/{:.1}",
            self.tag,
            self.pid,
            self.samples,
            self.seconds,
            self.rate,
            self.min_interval_ms,
            self.seconds * 1000.0 / self.samples.max(1) as f64,
            self.max_interval_ms
        );
        println!(
            "lsof[{}]: all remotes seen={:?}",
            self.tag, self.all_remotes
        );
        println!(
            "lsof[{}]: NON-LOOPBACK remotes={:?}",
            self.tag, self.non_loopback_remotes
        );
    }
}
