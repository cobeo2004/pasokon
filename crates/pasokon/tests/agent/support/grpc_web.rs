use std::net::SocketAddr;
use std::sync::Arc;

use cua_spacesd_client::transport::TransportPreference;
use cua_spacesd_client::{ConnectOptions, SpacesdClient};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub struct Reply {
    pub messages: Vec<Vec<u8>>,
    pub status: i32,
    pub message: String,
    pub hold: bool,
    keep_open: bool,
    details: Option<Vec<u8>>,
    wait: Option<Arc<tokio::sync::Notify>>,
}

impl Reply {
    pub fn ok(messages: Vec<Vec<u8>>) -> Self {
        Self {
            messages,
            status: 0,
            message: String::new(),
            hold: false,
            keep_open: false,
            details: None,
            wait: None,
        }
    }

    pub fn error(status: i32) -> Self {
        Self {
            messages: Vec::new(),
            status,
            message: String::new(),
            hold: false,
            keep_open: false,
            details: None,
            wait: None,
        }
    }

    #[allow(dead_code)]
    pub fn with_details(status: i32, details: Vec<u8>) -> Self {
        Self {
            messages: Vec::new(),
            status,
            message: String::new(),
            hold: false,
            keep_open: false,
            details: Some(details),
            wait: None,
        }
    }

    #[allow(dead_code)]
    pub fn delayed(wait: Arc<tokio::sync::Notify>, messages: Vec<Vec<u8>>) -> Self {
        Self {
            messages,
            status: 0,
            message: String::new(),
            hold: false,
            keep_open: false,
            details: None,
            wait: Some(wait),
        }
    }

    pub fn held(messages: Vec<Vec<u8>>) -> Self {
        Self {
            hold: true,
            ..Self::ok(messages)
        }
    }

    pub fn hold(messages: Vec<Vec<u8>>) -> Self {
        Self {
            keep_open: true,
            ..Self::ok(messages)
        }
    }
}

pub type Handler = Arc<dyn Fn(&str, &[u8]) -> Reply + Send + Sync>;

pub struct GrpcWebServer {
    pub addr: SocketAddr,
    task: JoinHandle<()>,
}

impl Drop for GrpcWebServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl GrpcWebServer {
    pub async fn start(handler: impl Fn(&str, &[u8]) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind fake");
        let addr = listener.local_addr().expect("fake address");
        let handler: Handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    serve(stream, handler).await;
                });
            }
        });
        Self { addr, task }
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

async fn serve(stream: tokio::net::TcpStream, handler: Handler) {
    let (read, mut write) = stream.into_split();
    let mut reader = BufReader::new(read);
    let mut line = String::new();
    if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
        return;
    }
    let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
    let mut content_length = 0usize;
    let mut chunked = false;
    loop {
        line.clear();
        if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
            if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            line.clear();
            if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                break;
            }
            let size = usize::from_str_radix(line.trim(), 16).unwrap_or(0);
            if size == 0 {
                break;
            }
            let mut chunk = vec![0u8; size];
            if reader.read_exact(&mut chunk).await.is_err() {
                break;
            }
            body.extend_from_slice(&chunk);
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf).await;
        }
    } else if content_length > 0 {
        body.resize(content_length, 0);
        if reader.read_exact(&mut body).await.is_err() {
            return;
        }
    }
    let payload = unframe(&body);
    let reply = handler(&path, payload);
    if let Some(wait) = reply.wait.clone() {
        wait.notified().await;
    }
    if reply.hold {
        let head = "HTTP/1.1 200 OK\r\ncontent-type: application/grpc-web+proto\r\ntransfer-encoding: chunked\r\nconnection: keep-alive\r\n\r\n";
        let _ = write.write_all(head.as_bytes()).await;
        for message in &reply.messages {
            let mut frame_bytes = Vec::new();
            frame(&mut frame_bytes, 0, message);
            let size = format!("{:x}\r\n", frame_bytes.len());
            let _ = write.write_all(size.as_bytes()).await;
            let _ = write.write_all(&frame_bytes).await;
            let _ = write.write_all(b"\r\n").await;
        }
        let _ = write.flush().await;
        let mut byte = [0u8; 1];
        let _ = reader.read(&mut byte).await;
        return;
    }
    let mut frames = Vec::new();
    for message in &reply.messages {
        frame(&mut frames, 0, message);
    }
    if reply.keep_open {
        let head = "HTTP/1.1 200 OK\r\ncontent-type: application/grpc-web+proto\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n";
        let _ = write.write_all(head.as_bytes()).await;
        if !frames.is_empty() {
            let chunk = format!("{:x}\r\n", frames.len());
            let _ = write.write_all(chunk.as_bytes()).await;
            let _ = write.write_all(&frames).await;
            let _ = write.write_all(b"\r\n").await;
        }
        let _ = write.flush().await;
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        return;
    }
    let mut trailers = format!("grpc-status: {}\r\n", reply.status);
    if !reply.message.is_empty() {
        trailers.push_str(&format!("grpc-message: {}\r\n", reply.message));
    }
    if let Some(details) = &reply.details {
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(details);
        trailers.push_str(&format!("grpc-status-details-bin: {encoded}\r\n"));
    }
    frame(&mut frames, 0x80, trailers.as_bytes());
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/grpc-web+proto\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        frames.len()
    );
    let _ = write.write_all(head.as_bytes()).await;
    let _ = write.write_all(&frames).await;
    let _ = write.flush().await;
}

fn unframe(body: &[u8]) -> &[u8] {
    if body.len() < 5 || body[0] != 0 {
        return &[];
    }
    let len = u32::from_be_bytes([body[1], body[2], body[3], body[4]]) as usize;
    let end = (5 + len).min(body.len());
    &body[5..end]
}

fn frame(out: &mut Vec<u8>, kind: u8, data: &[u8]) {
    out.push(kind);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
}

pub fn varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

pub fn field_varint(out: &mut Vec<u8>, field: u32, value: u64) {
    varint(out, u64::from(field) << 3);
    varint(out, value);
}

pub fn field_bytes(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    varint(out, (u64::from(field) << 3) | 2);
    varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

pub fn field_msg(out: &mut Vec<u8>, field: u32, message: &[u8]) {
    field_bytes(out, field, message);
}

pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

pub async fn client(url: &str) -> SpacesdClient {
    let options = ConnectOptions::parse(url)
        .expect("parse fake url")
        .transport(TransportPreference::GrpcWeb)
        .probe(false);
    SpacesdClient::connect(options).await.expect("connect fake")
}
