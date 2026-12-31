//! The fake Space's `/media` WebSocket server and its recorded connections.

use std::collections::VecDeque;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::Request;

use super::space::SpaceState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Received {
    Binary(Vec<u8>),
    Text(String),
    Close,
}

type Captured = Arc<std::sync::Mutex<Option<(Vec<(String, String)>, String)>>>;

pub enum Command {
    Send(Message),
    Close,
}

pub struct Connection {
    pub sender: Option<mpsc::UnboundedSender<Command>>,
    pub received: Vec<Received>,
    pub open: bool,
    pub headers: Vec<(String, String)>,
    pub target: String,
    pub scripts: VecDeque<Vec<Message>>,
}

impl Connection {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub async fn serve(state: Arc<SpaceState>, stream: TcpStream) {
    let captured: Captured = Arc::new(std::sync::Mutex::new(None));
    let capture = Arc::clone(&captured);
    let callback = move |request: &Request, response| {
        let headers = request
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    String::from_utf8_lossy(value.as_bytes()).to_string(),
                )
            })
            .collect();
        let target = request.uri().to_string();
        if let Ok(mut slot) = capture.lock() {
            *slot = Some((headers, target));
        }
        Ok(response)
    };
    let Ok(mut socket) = tokio_tungstenite::accept_hdr_async(stream, callback).await else {
        return;
    };
    let (headers, target) = captured
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
        .unwrap_or_default();
    let (sender, mut commands) = mpsc::unbounded_channel::<Command>();
    let index = {
        let mut media = state.lock_media();
        let index = media.len();
        media.push(Connection {
            sender: Some(sender),
            received: Vec::new(),
            open: true,
            headers,
            target,
            scripts: VecDeque::new(),
        });
        index
    };
    state.bump();
    let script = {
        let mut media = state.lock_media();
        media[index].scripts.pop_front().unwrap_or_default()
    };
    for message in script {
        if socket.send(message).await.is_err() {
            state.mark_closed(index);
            return;
        }
    }
    loop {
        tokio::select! {
            command = commands.recv() => {
                match command {
                    Some(Command::Send(message)) => {
                        if socket.send(message).await.is_err() {
                            break;
                        }
                    }
                    Some(Command::Close) | None => {
                        let _ = socket.close(None).await;
                        break;
                    }
                }
            }
            message = socket.next() => {
                match message {
                    Some(Ok(Message::Binary(bytes))) => {
                        state.record(index, Received::Binary(bytes.to_vec()));
                    }
                    Some(Ok(Message::Text(text))) => {
                        state.record(index, Received::Text(text.as_str().to_string()));
                    }
                    Some(Ok(Message::Close(_))) => {
                        state.record(index, Received::Close);
                        break;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => break,
                }
            }
        }
    }
    state.mark_closed(index);
}

impl SpaceState {
    pub fn push_media_script(&self, index: usize, messages: Vec<Message>) {
        let mut media = self.lock_media();
        if let Some(connection) = media.get_mut(index) {
            connection.scripts.push_back(messages);
        }
    }

    pub fn media_count(&self) -> usize {
        self.lock_media().len()
    }

    pub fn media_header(&self, index: usize, name: &str) -> Option<String> {
        let media = self.lock_media();
        media
            .get(index)
            .and_then(|connection| connection.header(name).map(str::to_string))
    }

    pub fn media_headers(&self, index: usize) -> Vec<(String, String)> {
        let media = self.lock_media();
        media
            .get(index)
            .map(|c| c.headers.clone())
            .unwrap_or_default()
    }

    pub fn media_target(&self, index: usize) -> String {
        let media = self.lock_media();
        media
            .get(index)
            .map(|c| c.target.clone())
            .unwrap_or_default()
    }

    pub fn media_open(&self, index: usize) -> bool {
        let media = self.lock_media();
        media.get(index).is_some_and(|c| c.open)
    }

    pub fn media_send_binary(&self, index: usize, bytes: Vec<u8>) {
        let sender = {
            let media = self.lock_media();
            media.get(index).and_then(|c| c.sender.clone())
        };
        if let Some(sender) = sender {
            let _ = sender.send(Command::Send(Message::Binary(bytes.into())));
        }
    }

    pub fn media_close(&self, index: usize) {
        let sender = {
            let media = self.lock_media();
            media.get(index).and_then(|c| c.sender.clone())
        };
        if let Some(sender) = sender {
            let _ = sender.send(Command::Close);
        }
    }

    pub fn media_received(&self, index: usize) -> Vec<Received> {
        let media = self.lock_media();
        media
            .get(index)
            .map(|c| c.received.clone())
            .unwrap_or_default()
    }

    pub async fn wait_media_connections(&self, count: usize) {
        self.wait(|state| (state.media_count() >= count).then_some(()))
            .await;
    }

    pub async fn wait_media_received(&self, index: usize, count: usize) -> Vec<Received> {
        self.wait(|state| {
            let received = state.media_received(index);
            (received.len() >= count).then_some(received)
        })
        .await
    }

    pub async fn wait_media_closed(&self, index: usize) {
        self.wait(|state| (!state.media_open(index)).then_some(()))
            .await;
    }

    pub(super) fn record(&self, index: usize, received: Received) {
        {
            let mut media = self.lock_media();
            if let Some(connection) = media.get_mut(index) {
                connection.received.push(received);
            }
        }
        self.bump();
    }

    pub(super) fn mark_closed(&self, index: usize) {
        {
            let mut media = self.lock_media();
            if let Some(connection) = media.get_mut(index) {
                connection.open = false;
                connection.sender = None;
            }
        }
        self.bump();
    }
}
