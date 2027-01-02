#![allow(dead_code)]

//! A small scripted HTTP/1.1 server on 127.0.0.1 for download tests.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub ordinal: usize,
    pub at: Instant,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn range_start(&self) -> Option<u64> {
        let value = self.header("range")?;
        let rest = value.strip_prefix("bytes=")?;
        let (start, _) = rest.split_once('-')?;
        start.trim().parse().ok()
    }

    pub fn authorization(&self) -> Option<&str> {
        self.header("authorization")
    }
}

#[derive(Clone)]
pub enum Reply {
    Full {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    Cut {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    Hold,
    HoldAfter {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    Trickle {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        chunk: usize,
        delay: Duration,
    },
}

impl Reply {
    pub fn full(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self::Full {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn redirect(location: &str) -> Self {
        Self::Full {
            status: 302,
            headers: vec![("Location".to_string(), location.to_string())],
            body: Vec::new(),
        }
    }
}

pub struct TestServer {
    pub port: u16,
    pub requests: Arc<Mutex<Vec<Request>>>,
    task: JoinHandle<()>,
}

impl TestServer {
    pub async fn start(handler: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let handler: Arc<dyn Fn(&Request) -> Reply + Send + Sync> = Arc::new(handler);
        let task = tokio::spawn(async move {
            let counts: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let recorded = Arc::clone(&recorded);
                let handler = Arc::clone(&handler);
                let counts = Arc::clone(&counts);
                tokio::spawn(async move {
                    let _ = handle_connection(stream, recorded, handler, counts).await;
                });
            }
        });
        Self {
            port,
            requests,
            task,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{}", self.port, path)
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn count_path(&self, path: &str) -> usize {
        self.requests()
            .iter()
            .filter(|request| request.path == path)
            .count()
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle_connection(
    mut stream: TcpStream,
    recorded: Arc<Mutex<Vec<Request>>>,
    handler: Arc<dyn Fn(&Request) -> Reply + Send + Sync>,
    counts: Arc<Mutex<HashMap<String, usize>>>,
) -> std::io::Result<()> {
    let mut raw = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let read = stream.read(&mut buffer).await?;
        if read == 0 {
            return Ok(());
        }
        raw.extend_from_slice(&buffer[..read]);
        if find(&raw, b"\r\n\r\n").is_some() {
            break;
        }
        if raw.len() > 1024 * 1024 {
            return Ok(());
        }
    }
    let Some(request) = parse_request(&raw, &counts) else {
        return Ok(());
    };
    if let Ok(mut guard) = recorded.lock() {
        guard.push(request.clone());
    }
    let reply = handler(&request);
    write_reply(&mut stream, reply).await
}

fn parse_request(raw: &[u8], counts: &Arc<Mutex<HashMap<String, usize>>>) -> Option<Request> {
    let end = find(raw, b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..end]);
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let path = target
        .split('?')
        .next()
        .unwrap_or(target.as_str())
        .to_string();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    let ordinal = match counts.lock() {
        Ok(mut guard) => {
            let entry = guard.entry(path.clone()).or_insert(0);
            *entry += 1;
            *entry
        }
        Err(_) => 1,
    };
    Some(Request {
        method,
        target,
        path,
        headers,
        ordinal,
        at: Instant::now(),
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

async fn write_reply(stream: &mut TcpStream, reply: Reply) -> std::io::Result<()> {
    match reply {
        Reply::Full {
            status,
            headers,
            body,
        } => {
            write_head(stream, status, &headers, Some(body.len())).await?;
            stream.write_all(&body).await?;
            stream.flush().await?;
            let _ = stream.shutdown().await;
        }
        Reply::Cut {
            status,
            headers,
            body,
        } => {
            write_head(stream, status, &headers, None).await?;
            stream.write_all(&body).await?;
            stream.flush().await?;
            let _ = stream.shutdown().await;
        }
        Reply::Hold => {
            let mut byte = [0u8; 1];
            let _ = tokio::time::timeout(Duration::from_secs(20), stream.read(&mut byte)).await;
        }
        Reply::HoldAfter {
            status,
            headers,
            body,
        } => {
            write_head(stream, status, &headers, None).await?;
            stream.write_all(&body).await?;
            stream.flush().await?;
            let mut byte = [0u8; 1];
            let _ = tokio::time::timeout(Duration::from_secs(20), stream.read(&mut byte)).await;
        }
        Reply::Trickle {
            status,
            headers,
            body,
            chunk,
            delay,
        } => {
            write_head(stream, status, &headers, Some(body.len())).await?;
            let step = if chunk == 0 { 1 } else { chunk };
            for piece in body.chunks(step) {
                if stream.write_all(piece).await.is_err() {
                    return Ok(());
                }
                if stream.flush().await.is_err() {
                    return Ok(());
                }
                tokio::time::sleep(delay).await;
            }
            let _ = stream.shutdown().await;
        }
    }
    Ok(())
}

async fn write_head(
    stream: &mut TcpStream,
    status: u16,
    headers: &[(String, String)],
    length: Option<usize>,
) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} Status\r\n");
    let mut has_length = false;
    let mut has_connection = false;
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("content-length") {
            has_length = true;
        }
        if name.eq_ignore_ascii_case("connection") {
            has_connection = true;
        }
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    if !has_length && let Some(length) = length {
        head.push_str(&format!("Content-Length: {length}\r\n"));
    }
    if !has_connection {
        head.push_str("Connection: close\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await
}
