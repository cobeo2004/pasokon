//! Incremental reader for the viewer record stream.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::http;

pub struct Record {
    pub header: Value,
    pub payload: Vec<u8>,
}

impl Record {
    pub fn kind(&self) -> &str {
        self.header["type"].as_str().unwrap_or("")
    }

    pub fn viewer_id(&self) -> &str {
        self.header["viewerId"].as_str().unwrap_or("")
    }

    pub fn epoch(&self) -> u64 {
        self.header["epoch"].as_u64().unwrap_or(0)
    }

    pub fn key(&self) -> bool {
        self.header["key"].as_bool().unwrap_or(false)
    }

    pub fn why(&self) -> &str {
        self.header["why"].as_str().unwrap_or("")
    }
}

pub enum OpenResult {
    Stream(ViewerSocket),
    Error(http::Response),
}

pub async fn open_viewer(
    port: u16,
    headers: &[(String, String)],
    target: &str,
    body: &[u8],
) -> OpenResult {
    let bytes = http::encode("POST", target, headers, body);
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect server");
    stream.write_all(&bytes).await.expect("send request");
    let mut raw = Vec::new();
    let mut buffer = [0u8; 8192];
    let head_end = loop {
        let count = stream.read(&mut buffer).await.expect("read head");
        if count == 0 {
            return OpenResult::Error(http::parse(&raw));
        }
        raw.extend_from_slice(&buffer[..count]);
        if let Some(position) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .expect("status");
    if status != 200 {
        stream.read_to_end(&mut raw).await.expect("read error body");
        return OpenResult::Error(http::parse(&raw));
    }
    let mut response_headers = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            response_headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    let raw_body = raw[head_end + 4..].to_vec();
    let _ = response_headers;
    OpenResult::Stream(ViewerSocket {
        stream,
        raw: raw_body,
        decoded: Vec::new(),
        remaining: None,
        need_crlf: false,
        done: false,
    })
}

impl OpenResult {
    pub fn expect_stream(self) -> ViewerSocket {
        match self {
            OpenResult::Stream(stream) => stream,
            OpenResult::Error(response) => {
                panic!("open failed: {} {}", response.status, response.text())
            }
        }
    }

    pub fn expect_error(self) -> http::Response {
        match self {
            OpenResult::Error(response) => response,
            OpenResult::Stream(_) => panic!("open unexpectedly streamed"),
        }
    }
}

pub struct ViewerSocket {
    stream: TcpStream,
    raw: Vec<u8>,
    decoded: Vec<u8>,
    remaining: Option<usize>,
    need_crlf: bool,
    done: bool,
}

impl ViewerSocket {
    pub fn remote(&self) -> Option<SocketAddr> {
        self.stream.peer_addr().ok()
    }

    pub async fn record(&mut self) -> Option<Record> {
        let head = self.take(8).await?;
        let header_len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let payload_len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let header_bytes = self.take(header_len).await?;
        let payload = self.take(payload_len).await?;
        let header = serde_json::from_slice(&header_bytes).ok()?;
        Some(Record { header, payload })
    }

    pub async fn next_within(&mut self, limit: Duration) -> Option<Record> {
        tokio::time::timeout(limit, self.record())
            .await
            .ok()
            .flatten()
    }

    async fn take(&mut self, count: usize) -> Option<Vec<u8>> {
        while self.decoded.len() < count {
            self.process();
            if self.decoded.len() >= count {
                break;
            }
            if self.done {
                return None;
            }
            let mut buffer = [0u8; 64 * 1024];
            let read = self.stream.read(&mut buffer).await.ok()?;
            if read == 0 {
                self.done = true;
            } else {
                self.raw.extend_from_slice(&buffer[..read]);
            }
        }
        let bytes: Vec<u8> = self.decoded.drain(..count).collect();
        Some(bytes)
    }

    fn process(&mut self) {
        loop {
            if let Some(remaining) = self.remaining {
                let take = remaining.min(self.raw.len());
                if take > 0 {
                    self.decoded.extend_from_slice(&self.raw[..take]);
                    self.raw.drain(..take);
                }
                let left = remaining - take;
                if left == 0 {
                    self.remaining = None;
                    self.need_crlf = true;
                } else {
                    self.remaining = Some(left);
                    return;
                }
            }
            if self.need_crlf {
                if self.raw.len() < 2 {
                    return;
                }
                self.raw.drain(..2);
                self.need_crlf = false;
            }
            let Some(position) = self.raw.windows(2).position(|window| window == b"\r\n") else {
                return;
            };
            let line = String::from_utf8_lossy(&self.raw[..position]);
            let size_text = line.split(';').next().unwrap_or("").trim();
            let Ok(size) = usize::from_str_radix(size_text, 16) else {
                self.done = true;
                return;
            };
            self.raw.drain(..position + 2);
            if size == 0 {
                self.done = true;
                return;
            }
            self.remaining = Some(size);
        }
    }
}
