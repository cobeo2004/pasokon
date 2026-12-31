#![allow(dead_code)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pasokon::client::{Agent, DaemonClient, Space};
use pasokon::codemode::{self, Report};
use pasokon_core::SpaceId;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::daemon_file;
use crate::harness::{self, Harness};

pub struct Desk {
    pub h: Harness,
    pub id: SpaceId,
    pub data: tempfile::TempDir,
}

pub async fn desk() -> Desk {
    let h = harness::start().await;
    let id = h.create_space("Desk").await;
    let data = tempfile::TempDir::new().expect("temp data dir");
    let desk = Desk { h, id, data };
    desk.write_info(desk.h.port());
    desk
}

impl Desk {
    pub fn write_info(&self, port: u16) {
        daemon_file::write_info(
            self.data.path(),
            port,
            std::process::id(),
            self.h.server.agent_token(),
        );
    }

    pub fn client(&self) -> DaemonClient {
        self.write_info(self.h.port());
        self.make_client()
    }

    pub fn client_at(&self, port: u16) -> DaemonClient {
        self.write_info(port);
        self.make_client()
    }

    fn make_client(&self) -> DaemonClient {
        DaemonClient::with_data_dir(
            Agent {
                id: "agent-a".to_string(),
                label: "Agent A".to_string(),
            },
            Space {
                id: Some(self.id.to_string()),
                env: None,
                cwd: None,
            },
            |_| None,
            self.data.path().to_path_buf(),
        )
    }

    pub async fn eval(&self, script: &str, seconds: u64) -> Report {
        let client = self.client();
        codemode::run(
            &client,
            script.to_string(),
            Duration::from_secs(seconds),
            CancellationToken::new(),
        )
        .await
    }

    pub async fn json(&self, script: &str, seconds: u64) -> Value {
        report_json(self.eval(script, seconds).await)
    }

    pub async fn json_at(&self, port: u16, script: &str, seconds: u64) -> Value {
        let client = self.client_at(port);
        let report = codemode::run(
            &client,
            script.to_string(),
            Duration::from_secs(seconds),
            CancellationToken::new(),
        )
        .await;
        report_json(report)
    }

    pub async fn run_with(
        &self,
        script: &str,
        seconds: u64,
        cancel: CancellationToken,
        callback: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Report {
        let client = self.client();
        codemode::run_with(
            &client,
            script.to_string(),
            Duration::from_secs(seconds),
            cancel,
            callback,
        )
        .await
    }
}

pub fn report_json(report: Report) -> Value {
    serde_json::to_value(&report).expect("report JSON")
}

pub fn run_task(
    client: DaemonClient,
    script: String,
    seconds: u64,
    cancel: CancellationToken,
) -> JoinHandle<Report> {
    tokio::spawn(async move {
        codemode::run(&client, script, Duration::from_secs(seconds), cancel).await
    })
}

pub async fn wait_report(handle: JoinHandle<Report>) -> Value {
    let report = tokio::time::timeout(Duration::from_secs(6), handle)
        .await
        .expect("script finished in time")
        .expect("script joined");
    report_json(report)
}

pub struct CountingProxy {
    pub port: u16,
    state: Arc<ProxyState>,
    task: JoinHandle<()>,
}

struct ProxyState {
    upstream: u16,
    delay: Duration,
    active: AtomicUsize,
    max_active: AtomicUsize,
    paths: Mutex<Vec<String>>,
}

impl CountingProxy {
    pub async fn start(upstream: u16, delay: Duration) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind proxy");
        let port = listener.local_addr().expect("proxy addr").port();
        let state = Arc::new(ProxyState {
            upstream,
            delay,
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            paths: Mutex::new(Vec::new()),
        });
        let shared = Arc::clone(&state);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let state = Arc::clone(&shared);
                tokio::spawn(async move {
                    serve(stream, state).await;
                });
            }
        });
        Self { port, state, task }
    }

    pub fn max_active(&self) -> usize {
        self.state.max_active.load(Ordering::SeqCst)
    }

    pub fn paths(&self) -> Vec<String> {
        self.state
            .paths
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn count_for(&self, path: &str) -> usize {
        self.paths()
            .iter()
            .filter(|item| item.ends_with(path))
            .count()
    }
}

impl Drop for CountingProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve(mut client: TcpStream, state: Arc<ProxyState>) {
    let Some(request) = read_request(&mut client).await else {
        return;
    };
    if let Some(line) = request.split(|byte| *byte == b'\r').next()
        && let Ok(text) = std::str::from_utf8(line)
    {
        let path = text.split_whitespace().nth(1).unwrap_or("").to_string();
        if let Ok(mut paths) = state.paths.lock() {
            paths.push(path);
        }
    }
    let active = state.active.fetch_add(1, Ordering::SeqCst) + 1;
    state.max_active.fetch_max(active, Ordering::SeqCst);
    struct Guard(Arc<ProxyState>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.active.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let guard = Guard(Arc::clone(&state));
    if !state.delay.is_zero() {
        tokio::time::sleep(state.delay).await;
    }
    let rewritten = rewrite_host(&request, state.upstream);
    let mut response = Vec::new();
    if let Ok(mut upstream) = TcpStream::connect(("127.0.0.1", state.upstream)).await
        && upstream.write_all(&rewritten).await.is_ok()
    {
        let _ = upstream.read_to_end(&mut response).await;
    }
    drop(guard);
    let _ = client.write_all(&response).await;
    let _ = client.shutdown().await;
}

async fn read_request(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let mut temp = [0u8; 8192];
    let mut head_end = None;
    let mut content_length = 0usize;
    loop {
        let count = stream.read(&mut temp).await.ok()?;
        if count == 0 {
            return (!buf.is_empty()).then_some(buf);
        }
        buf.extend_from_slice(&temp[..count]);
        if head_end.is_none()
            && let Some(position) = buf.windows(4).position(|window| window == b"\r\n\r\n")
        {
            let end = position + 4;
            head_end = Some(end);
            let head = String::from_utf8_lossy(&buf[..position]);
            for line in head.lines() {
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    content_length = value.trim().parse().unwrap_or(0);
                }
            }
        }
        if let Some(end) = head_end
            && buf.len() >= end + content_length
        {
            return Some(buf);
        }
    }
}

fn rewrite_host(request: &[u8], upstream: u16) -> Vec<u8> {
    let Some(position) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
        return request.to_vec();
    };
    let head = String::from_utf8_lossy(&request[..position]);
    let mut lines = head.split("\r\n");
    let mut out = String::new();
    if let Some(first) = lines.next() {
        out.push_str(first);
        out.push_str("\r\n");
    }
    for line in lines {
        if line
            .split_once(':')
            .is_some_and(|(name, _)| name.eq_ignore_ascii_case("host"))
        {
            out.push_str(&format!("Host: 127.0.0.1:{upstream}\r\n"));
        } else if line
            .split_once(':')
            .is_some_and(|(name, _)| name.eq_ignore_ascii_case("connection"))
        {
        } else {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out.push_str("Connection: close\r\n\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(&request[position + 4..]);
    bytes
}
