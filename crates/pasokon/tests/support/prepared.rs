#![allow(dead_code)]
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

type Handler = Arc<dyn Fn(usize, &[u8]) -> Reply + Send + Sync>;

pub enum Reply {
    Bytes(Vec<u8>),
    Slow(Duration, Vec<u8>),
    Cut,
    Hold,
}

pub struct Prepared {
    pub port: u16,
    requests: Arc<Mutex<Vec<Vec<u8>>>>,
    times: Arc<Mutex<Vec<Instant>>>,
    task: JoinHandle<()>,
}

impl Prepared {
    pub async fn start(handler: impl Fn(usize, &[u8]) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let times = Arc::new(Mutex::new(Vec::new()));
        let recorded_times = Arc::clone(&times);
        let handler: Handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            let mut index = 0usize;
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let current = index;
                index += 1;
                let request = read_request(&mut stream).await.unwrap_or_default();
                if let Ok(mut guard) = recorded.lock() {
                    guard.push(request.clone());
                }
                if let Ok(mut guard) = recorded_times.lock() {
                    guard.push(Instant::now());
                }
                match handler(current, &request) {
                    Reply::Bytes(bytes) => {
                        let _ = stream.write_all(&bytes).await;
                        let _ = stream.flush().await;
                        let _ = stream.shutdown().await;
                    }
                    Reply::Slow(delay, bytes) => {
                        tokio::time::sleep(delay).await;
                        let _ = stream.write_all(&bytes).await;
                        let _ = stream.flush().await;
                        let _ = stream.shutdown().await;
                    }
                    Reply::Cut => {}
                    Reply::Hold => {
                        tokio::time::sleep(Duration::from_secs(600)).await;
                    }
                }
            }
        });
        Self {
            port,
            requests,
            times,
            task,
        }
    }

    pub fn count(&self) -> usize {
        self.requests.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    pub fn requests(&self) -> Vec<Vec<u8>> {
        self.requests
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn times(&self) -> Vec<Instant> {
        self.times
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

impl Drop for Prepared {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> Option<Vec<u8>> {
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
            && let Some(position) = find(&buf, b"\r\n\r\n")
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

pub fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub fn header(request: &[u8], name: &str) -> Option<String> {
    let end = find(request, b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&request[..end]);
    for line in head.lines().skip(1) {
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case(name)
        {
            return Some(value.trim().to_string());
        }
    }
    None
}

pub fn request_line(request: &[u8]) -> String {
    let text = String::from_utf8_lossy(request);
    text.lines().next().unwrap_or("").to_string()
}

pub fn body(request: &[u8]) -> &[u8] {
    match find(request, b"\r\n\r\n") {
        Some(position) => &request[position + 4..],
        None => &[],
    }
}

pub fn request_json(request: &[u8]) -> Value {
    serde_json::from_slice(body(request)).expect("JSON request body")
}

pub fn response(status: u16, body: &[u8]) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

pub fn ok_result(result: &Value) -> Vec<u8> {
    response(200, json!({"result": result}).to_string().as_bytes())
}

pub fn error_response(status: u16, code: &str, message: &str) -> Vec<u8> {
    response(
        status,
        json!({"error": {"code": code, "message": message}})
            .to_string()
            .as_bytes(),
    )
}
