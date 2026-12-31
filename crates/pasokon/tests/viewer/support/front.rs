//! A fake spacesd front: WebSocket media on GET /media, gRPC-Web elsewhere.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use super::grpc::handle;
use super::media::MediaHub;
use super::state::State;
use crate::support::grpc_web::GrpcWebServer;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WsReceived {
    Text(String),
    Binary(Vec<u8>),
    Pong(Vec<u8>),
    Close,
}

pub enum WsStep {
    Message(Message),
    Close,
}

pub use super::state::{OpenMode, ShotReply};

const MEDIA_PREFIX: &str = "GET /media";

pub struct Front {
    pub state: Arc<State>,
    pub media: Arc<MediaHub>,
    port: u16,
    _grpc: GrpcWebServer,
    task: JoinHandle<()>,
}

impl Drop for Front {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Front {
    pub async fn start() -> Self {
        let state = Arc::new(State::new());
        let media = Arc::new(MediaHub::new());
        let handler_state = Arc::clone(&state);
        let grpc =
            GrpcWebServer::start(move |path, payload| handle(path, payload, &handler_state)).await;
        let grpc_addr = grpc.addr;
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind front");
        let port = listener.local_addr().expect("front addr").port();
        let accept_media = Arc::clone(&media);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let media = Arc::clone(&accept_media);
                tokio::spawn(async move {
                    route(stream, grpc_addr, media).await;
                });
            }
        });
        Self {
            state,
            media,
            port,
            _grpc: grpc,
            task,
        }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

async fn route(mut stream: TcpStream, grpc_addr: SocketAddr, media: Arc<MediaHub>) {
    let mut buffer = [0u8; 8192];
    loop {
        match stream.peek(&mut buffer).await {
            Ok(0) | Err(_) => return,
            Ok(count) => {
                if let Some(position) = buffer[..count]
                    .windows(2)
                    .position(|window| window == b"\r\n")
                {
                    let line = String::from_utf8_lossy(&buffer[..position]);
                    if line.starts_with(MEDIA_PREFIX) {
                        media.serve(stream).await;
                    } else if let Ok(mut upstream) = TcpStream::connect(grpc_addr).await {
                        let _ = tokio::io::copy_bidirectional(&mut stream, &mut upstream).await;
                    }
                    return;
                }
                tokio::task::yield_now().await;
            }
        }
    }
}
