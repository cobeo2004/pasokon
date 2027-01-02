//! A fake Space: its own HTTP/1.1 port with pinned pages, gRPC-Web and `/media`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use super::media::{self, Connection};
use super::pages;

pub struct Recorded {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Recorded {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn header_values(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct ViewerTicketRecord {
    pub policy: i32,
    pub ttl_seconds: i64,
    pub clipboard: bool,
    pub files_root: String,
    pub audio_uplink: bool,
    pub principal_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OpenRecord {
    pub media_session_id: String,
    pub ticket: String,
    pub policy: i32,
    pub max_fps: u32,
    pub max_dimension: u32,
    pub codecs: Vec<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    Ok,
    Hold,
    ErrorPlain,
    Malformed,
    Oversized,
}

pub struct RequestData {
    pub method: String,
    pub target: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RequestData {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub struct SpaceState {
    pub changed: watch::Sender<u64>,
    pages: Mutex<BTreeMap<String, Vec<u8>>>,
    overrides: Mutex<BTreeMap<String, Vec<u8>>>,
    requests: Mutex<Vec<Recorded>>,
    ticket_requests: Mutex<Vec<ViewerTicketRecord>>,
    tickets: Mutex<Vec<String>>,
    open_requests: Mutex<Vec<OpenRecord>>,
    open_mode: Mutex<OpenMode>,
    open_hold: Mutex<Option<Arc<Notify>>>,
    closes: Mutex<Vec<String>>,
    close_error: Mutex<Option<i32>>,
    close_hold: Mutex<Option<Arc<Notify>>>,
    next: AtomicU64,
    ticket_marker: Mutex<String>,
    extra_headers: AtomicBool,
    status_override: Mutex<Option<u16>>,
    media: Mutex<Vec<Connection>>,
}

impl SpaceState {
    pub fn new() -> Self {
        let (changed, _) = watch::channel(0u64);
        let mut map = BTreeMap::new();
        for name in pages::NAMES {
            if let Some(bytes) = pages::file(name) {
                map.insert(name.to_string(), bytes);
            }
        }
        Self {
            changed,
            pages: Mutex::new(map),
            overrides: Mutex::new(BTreeMap::new()),
            requests: Mutex::new(Vec::new()),
            ticket_requests: Mutex::new(Vec::new()),
            tickets: Mutex::new(Vec::new()),
            open_requests: Mutex::new(Vec::new()),
            open_mode: Mutex::new(OpenMode::Ok),
            open_hold: Mutex::new(None),
            closes: Mutex::new(Vec::new()),
            close_error: Mutex::new(None),
            close_hold: Mutex::new(None),
            next: AtomicU64::new(1),
            ticket_marker: Mutex::new("cua-ticket-MARK".to_string()),
            extra_headers: AtomicBool::new(false),
            status_override: Mutex::new(None),
            media: Mutex::new(Vec::new()),
        }
    }

    pub fn bump(&self) {
        self.changed
            .send_modify(|value| *value = value.wrapping_add(1));
    }

    pub async fn wait<T>(&self, mut check: impl FnMut(&Self) -> Option<T>) -> T {
        let mut receiver = self.changed.subscribe();
        loop {
            let _ = *receiver.borrow_and_update();
            if let Some(value) = check(self) {
                return value;
            }
            if receiver.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    pub fn override_page(&self, name: &str, bytes: Vec<u8>) {
        self.overrides
            .lock()
            .unwrap()
            .insert(name.to_string(), bytes);
    }

    pub fn clear_page_override(&self, name: &str) {
        self.overrides.lock().unwrap().remove(name);
    }

    fn page(&self, name: &str) -> Option<Vec<u8>> {
        if let Some(bytes) = self.overrides.lock().unwrap().get(name) {
            return Some(bytes.clone());
        }
        self.pages.lock().unwrap().get(name).cloned()
    }

    pub fn requests(&self) -> Vec<Recorded> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|request| Recorded {
                method: request.method.clone(),
                target: request.target.clone(),
                headers: request.headers.clone(),
                body: request.body.clone(),
            })
            .collect()
    }

    pub fn viewer_ticket_requests(&self) -> Vec<ViewerTicketRecord> {
        self.ticket_requests.lock().unwrap().clone()
    }

    pub fn issued_tickets(&self) -> Vec<String> {
        self.tickets.lock().unwrap().clone()
    }

    pub fn open_requests(&self) -> Vec<OpenRecord> {
        self.open_requests.lock().unwrap().clone()
    }

    pub fn set_open_mode(&self, mode: OpenMode) {
        *self.open_mode.lock().unwrap() = mode;
    }

    pub fn open_gate(&self) -> Option<Arc<Notify>> {
        self.open_hold.lock().unwrap().clone()
    }

    pub fn release_open(&self) {
        if let Some(gate) = self.open_hold.lock().unwrap().take() {
            gate.notify_waiters();
        }
    }

    pub fn hold_next_close(&self) -> Arc<Notify> {
        let gate = Arc::new(Notify::new());
        *self.close_hold.lock().unwrap() = Some(Arc::clone(&gate));
        gate
    }

    pub fn release_close(&self) {
        if let Some(gate) = self.close_hold.lock().unwrap().take() {
            gate.notify_waiters();
        }
    }

    pub fn closes(&self) -> Vec<String> {
        self.closes.lock().unwrap().clone()
    }

    pub fn set_next_close_error(&self, code: i32) {
        *self.close_error.lock().unwrap() = Some(code);
    }

    pub fn take_close_error(&self) -> Option<i32> {
        self.close_error.lock().unwrap().take()
    }

    pub fn set_extra_headers(&self, on: bool) {
        self.extra_headers.store(on, Ordering::SeqCst);
    }

    pub fn extra_headers(&self) -> bool {
        self.extra_headers.load(Ordering::SeqCst)
    }

    pub fn set_status_override(&self, status: Option<u16>) {
        *self.status_override.lock().unwrap() = status;
    }

    pub fn status_override(&self) -> Option<u16> {
        *self.status_override.lock().unwrap()
    }

    pub fn set_ticket_marker(&self, marker: &str) {
        *self.ticket_marker.lock().unwrap() = marker.to_string();
    }

    pub fn ticket_marker(&self) -> String {
        self.ticket_marker.lock().unwrap().clone()
    }

    pub fn next_number(&self) -> u64 {
        self.next.fetch_add(1, Ordering::SeqCst)
    }

    pub fn record_ticket_request(&self, record: ViewerTicketRecord) {
        self.ticket_requests.lock().unwrap().push(record);
    }

    pub fn record_ticket(&self, ticket: String) {
        self.tickets.lock().unwrap().push(ticket);
    }

    pub fn record_open(&self, record: OpenRecord) {
        self.open_requests.lock().unwrap().push(record);
    }

    pub fn open_mode(&self) -> OpenMode {
        *self.open_mode.lock().unwrap()
    }

    pub fn set_open_hold(&self, gate: Arc<Notify>) {
        *self.open_hold.lock().unwrap() = Some(gate);
    }

    pub fn record_close(&self, id: String) {
        self.closes.lock().unwrap().push(id);
    }

    pub fn take_close_hold(&self) -> Option<Arc<Notify>> {
        self.close_hold.lock().unwrap().take()
    }

    pub fn lock_media(&self) -> MutexGuard<'_, Vec<Connection>> {
        match self.media.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

pub struct FakeSpace {
    pub state: Arc<SpaceState>,
    pub port: u16,
    task: JoinHandle<()>,
}

impl Drop for FakeSpace {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeSpace {
    pub async fn start() -> Self {
        let state = Arc::new(SpaceState::new());
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind fake");
        let port = listener.local_addr().expect("fake addr").port();
        let accept_state = Arc::clone(&state);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let state = Arc::clone(&accept_state);
                tokio::spawn(async move {
                    handle(state, stream).await;
                });
            }
        });
        Self { state, port, task }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

async fn handle(state: Arc<SpaceState>, mut stream: TcpStream) {
    let first = loop {
        let mut peek = [0u8; 2048];
        let count = match stream.peek(&mut peek).await {
            Ok(0) | Err(_) => return,
            Ok(count) => count,
        };
        if let Some(position) = peek[..count].windows(2).position(|w| w == b"\r\n") {
            break String::from_utf8_lossy(&peek[..position]).to_string();
        }
        tokio::task::yield_now().await;
    };
    if first.starts_with("GET /media") {
        media::serve(state, stream).await;
        return;
    }
    let Some(request) = read_request(&mut stream).await else {
        return;
    };
    state.requests.lock().unwrap().push(Recorded {
        method: request.method.clone(),
        target: request.target.clone(),
        headers: request.headers.clone(),
        body: request.body.clone(),
    });
    if request.method == "GET" && request.path.starts_with("/viewer/") {
        let name = &request.path["/viewer/".len()..];
        match state.page(name) {
            Some(bytes) => {
                let content_type = pages::content_type(name).unwrap_or("application/octet-stream");
                let headers = vec![("content-type".to_string(), content_type.to_string())];
                respond(&mut stream, 200, &headers, &bytes).await;
            }
            None => respond(&mut stream, 404, &[], b"").await,
        }
        return;
    }
    if request.method == "POST" && request.path.starts_with("/cua.env.v1.") {
        super::grpc::serve(&state, &mut stream, &request).await;
        return;
    }
    respond(&mut stream, 404, &[], b"").await;
}

async fn read_request(stream: &mut TcpStream) -> Option<RequestData> {
    let mut raw = Vec::new();
    let mut buffer = [0u8; 8192];
    let head_end = loop {
        let count = stream.read(&mut buffer).await.ok()?;
        if count == 0 {
            return None;
        }
        raw.extend_from_slice(&buffer[..count]);
        if let Some(position) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break position;
        }
        if raw.len() > 64 * 1024 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    let mut body = raw[head_end + 4..].to_vec();
    let chunked = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding") && value.contains("chunked")
    });
    if chunked {
        loop {
            if let Some(decoded) = decode_chunked(&body) {
                body = decoded;
                break;
            }
            let count = stream.read(&mut buffer).await.ok()?;
            if count == 0 || body.len() > 2 * 1024 * 1024 {
                return None;
            }
            body.extend_from_slice(&buffer[..count]);
        }
    } else {
        let length = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.parse::<usize>().ok())
            .unwrap_or(0);
        while body.len() < length {
            let count = stream.read(&mut buffer).await.ok()?;
            if count == 0 {
                return None;
            }
            body.extend_from_slice(&buffer[..count]);
        }
        body.truncate(length);
    }
    let (path, _) = match target.split_once('?') {
        Some((path, query)) => (path.to_string(), Some(query.to_string())),
        None => (target.clone(), None),
    };
    Some(RequestData {
        method,
        target,
        path,
        headers,
        body,
    })
}

fn decode_chunked(raw: &[u8]) -> Option<Vec<u8>> {
    let mut rest = raw;
    let mut out = Vec::new();
    loop {
        let end = rest.windows(2).position(|w| w == b"\r\n")?;
        let text = std::str::from_utf8(&rest[..end]).ok()?;
        let size = usize::from_str_radix(text.split(';').next()?.trim(), 16).ok()?;
        rest = &rest[end + 2..];
        if size == 0 {
            return Some(out);
        }
        if rest.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

pub async fn respond(
    stream: &mut TcpStream,
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
) {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Status",
    };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\n");
    let mut has_length = false;
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("content-length") {
            has_length = true;
        }
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    if !has_length {
        head.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    head.push_str("connection: close\r\n\r\n");
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.flush().await;
}

pub fn frame(data: &[u8], flags: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + data.len());
    out.push(flags);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

pub fn trailer(status: i32, message: &str) -> Vec<u8> {
    let mut text = format!("grpc-status: {status}\r\n");
    if !message.is_empty() {
        text.push_str(&format!("grpc-message: {message}\r\n"));
    }
    frame(text.as_bytes(), 0x80)
}
