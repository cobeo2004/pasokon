#![allow(dead_code)]
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use crate::prepared::find;

pub struct RecordingProxy {
    pub port: u16,
    requests: Arc<Mutex<Vec<Vec<u8>>>>,
    task: JoinHandle<()>,
}

impl RecordingProxy {
    pub async fn start(upstream_port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind proxy");
        let port = listener.local_addr().expect("proxy addr").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let recorded = Arc::clone(&recorded);
                serve(stream, upstream_port, recorded).await;
            }
        });
        Self {
            port,
            requests,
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
}

impl Drop for RecordingProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve(mut client: TcpStream, upstream_port: u16, recorded: Arc<Mutex<Vec<Vec<u8>>>>) {
    let Some(request) = read_request(&mut client).await else {
        return;
    };
    if let Ok(mut guard) = recorded.lock() {
        guard.push(request.clone());
    }
    let rewritten = rewrite_host(&request, upstream_port);
    let Ok(mut upstream) = TcpStream::connect(("127.0.0.1", upstream_port)).await else {
        return;
    };
    if upstream.write_all(&rewritten).await.is_err() {
        return;
    }
    let (mut client_read, mut client_write) = client.into_split();
    let (mut upstream_read, mut upstream_write) = upstream.into_split();
    let mut from_client = vec![0u8; 64 * 1024];
    let mut from_upstream = vec![0u8; 64 * 1024];
    loop {
        tokio::select! {
            result = client_read.read(&mut from_client) => {
                match result {
                    Ok(0) | Err(_) => return,
                    Ok(count) => {
                        if upstream_write.write_all(&from_client[..count]).await.is_err() {
                            return;
                        }
                    }
                }
            }
            result = upstream_read.read(&mut from_upstream) => {
                match result {
                    Ok(0) | Err(_) => return,
                    Ok(count) => {
                        if client_write.write_all(&from_upstream[..count]).await.is_err() {
                            return;
                        }
                        let _ = client_write.flush().await;
                    }
                }
            }
        }
    }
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

fn rewrite_host(request: &[u8], upstream_port: u16) -> Vec<u8> {
    let Some(position) = find(request, b"\r\n\r\n") else {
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
            out.push_str(&format!("Host: 127.0.0.1:{upstream_port}\r\n"));
        } else {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(&request[position + 4..]);
    bytes
}
