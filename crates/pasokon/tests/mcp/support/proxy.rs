use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

struct ProxyState {
    upstream: u16,
    delay: Duration,
    active: AtomicUsize,
    max_active: AtomicUsize,
    paths: Mutex<Vec<String>>,
}

pub struct CountingProxy {
    pub port: u16,
    state: Arc<ProxyState>,
    task: JoinHandle<()>,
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
        match self.state.paths.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => Vec::new(),
        }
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
        && let Ok(mut paths) = state.paths.lock()
    {
        paths.push(text.split_whitespace().nth(1).unwrap_or("").to_string());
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
