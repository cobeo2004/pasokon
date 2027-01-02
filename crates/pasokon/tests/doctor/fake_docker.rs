use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub enum ImageReply {
    Present,
    Missing(String),
    Error { status: u16, body: String },
}

pub struct DockerConfig {
    pub mem_total: Option<u64>,
    pub image: ImageReply,
}

impl Default for DockerConfig {
    fn default() -> Self {
        Self {
            mem_total: Some(4 * 1024 * 1024 * 1024),
            image: ImageReply::Present,
        }
    }
}

pub struct FakeDocker {
    pub host: String,
    pub targets: Arc<Mutex<Vec<String>>>,
}

impl FakeDocker {
    pub fn start(socket: &Path, config: DockerConfig) -> Self {
        let _ = fs::remove_file(socket);
        let listener = UnixListener::bind(socket).expect("bind fake docker socket");
        let targets = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&targets);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                let seen = Arc::clone(&seen);
                let mem_total = config.mem_total;
                let image = match config.image {
                    ImageReply::Present => ImageState::Present,
                    ImageReply::Missing(ref body) => ImageState::Missing(body.clone()),
                    ImageReply::Error { status, ref body } => ImageState::Error {
                        status,
                        body: body.clone(),
                    },
                };
                thread::spawn(move || handle(stream, seen, mem_total, image));
            }
        });
        Self {
            host: format!("unix://{}", socket.display()),
            targets,
        }
    }
}

enum ImageState {
    Present,
    Missing(String),
    Error { status: u16, body: String },
}

fn handle(
    mut stream: UnixStream,
    seen: Arc<Mutex<Vec<String>>>,
    mem_total: Option<u64>,
    image: ImageState,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut raw = Vec::new();
    let mut chunk = [0u8; 1024];
    while !raw.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&raw);
    let first = text.lines().next().unwrap_or_default();
    let target = first
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();
    if let Ok(mut list) = seen.lock() {
        list.push(target.clone());
    }
    let (status, body) = if target.contains("/_ping") {
        (200, "OK".to_string())
    } else if target.contains("/info") {
        let body = match mem_total {
            Some(bytes) => format!("{{\"MemTotal\":{bytes}}}"),
            None => "{}".to_string(),
        };
        (200, body)
    } else if target.contains("/images/") {
        match &image {
            ImageState::Present => (200, "{\"Id\":\"sha256:fake\"}".to_string()),
            ImageState::Missing(body) | ImageState::Error { body, .. } => {
                let status = match &image {
                    ImageState::Missing(_) => 404,
                    ImageState::Error { status, .. } => *status,
                    ImageState::Present => 500,
                };
                (status, body.clone())
            }
        }
    } else {
        (404, "{\"message\":\"unknown fake route\"}".to_string())
    };
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

pub fn hung_docker(socket: &Path) -> String {
    let _ = fs::remove_file(socket);
    let listener = UnixListener::bind(socket).expect("bind hung docker socket");
    thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => held.push(stream),
                Err(_) => break,
            }
        }
    });
    format!("unix://{}", socket.display())
}
