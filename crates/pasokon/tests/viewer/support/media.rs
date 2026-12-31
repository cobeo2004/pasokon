//! Fake media WebSocket server connections.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

use super::front::{WsReceived, WsStep};

enum WsCommand {
    Send(Message),
    Close,
}

struct Connection {
    sender: Option<mpsc::UnboundedSender<WsCommand>>,
    received: Vec<WsReceived>,
    open: bool,
}

struct MediaInner {
    connections: Vec<Connection>,
    scripts: VecDeque<Vec<WsStep>>,
    silent_handshakes: usize,
    silent_seen: usize,
}

pub struct MediaHub {
    inner: Mutex<MediaInner>,
    changed: watch::Sender<u64>,
}

impl MediaHub {
    pub(crate) fn new() -> Self {
        let (changed, _) = watch::channel(0u64);
        Self {
            inner: Mutex::new(MediaInner {
                connections: Vec::new(),
                scripts: VecDeque::new(),
                silent_handshakes: 0,
                silent_seen: 0,
            }),
            changed,
        }
    }

    pub fn bump(&self) {
        self.changed
            .send_modify(|value| *value = value.wrapping_add(1));
    }

    pub async fn wait<T>(&self, mut check: impl FnMut(&Self) -> Option<T>) -> T {
        let mut receiver = self.changed.subscribe();
        loop {
            let _ = *receiver.borrow_and_update();
            if let Some(value) = check(self) {
                return value;
            }
            if receiver.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    pub fn push_script(&self, steps: Vec<WsStep>) {
        self.inner.lock().unwrap().scripts.push_back(steps);
    }

    pub fn silence_next_handshakes(&self, count: usize) {
        self.inner.lock().unwrap().silent_handshakes = count;
    }

    pub async fn wait_silent(&self, count: usize) {
        self.wait(|hub| (hub.inner.lock().unwrap().silent_seen >= count).then_some(()))
            .await;
    }

    pub fn connection_count(&self) -> usize {
        self.inner.lock().unwrap().connections.len()
    }

    pub async fn wait_connections(&self, count: usize) {
        self.wait(|hub| (hub.connection_count() >= count).then_some(()))
            .await;
    }

    pub fn send_message(&self, connection: usize, message: Message) {
        let sender = self
            .inner
            .lock()
            .unwrap()
            .connections
            .get(connection)
            .and_then(|entry| entry.sender.clone());
        if let Some(sender) = sender {
            let _ = sender.send(WsCommand::Send(message));
        }
    }

    pub fn send_binary(&self, connection: usize, bytes: Vec<u8>) {
        self.send_message(connection, Message::Binary(bytes.into()));
    }

    pub fn send_text(&self, connection: usize, text: &str) {
        self.send_message(connection, Message::text(text));
    }

    pub fn send_ping(&self, connection: usize, payload: &[u8]) {
        self.send_message(connection, Message::Ping(payload.to_vec().into()));
    }

    pub fn close(&self, connection: usize) {
        let sender = self
            .inner
            .lock()
            .unwrap()
            .connections
            .get(connection)
            .and_then(|entry| entry.sender.clone());
        if let Some(sender) = sender {
            let _ = sender.send(WsCommand::Close);
        }
    }

    pub fn received(&self, connection: usize) -> Vec<WsReceived> {
        self.inner
            .lock()
            .unwrap()
            .connections
            .get(connection)
            .map(|entry| entry.received.clone())
            .unwrap_or_default()
    }

    pub async fn wait_received(&self, connection: usize, count: usize) -> Vec<WsReceived> {
        self.wait(|hub| {
            let received = hub.received(connection);
            (received.len() >= count).then_some(received)
        })
        .await
    }

    pub(crate) async fn serve(self: &Arc<Self>, stream: TcpStream) {
        let silent = {
            let mut inner = self.inner.lock().unwrap();
            if inner.silent_handshakes > 0 {
                inner.silent_handshakes -= 1;
                inner.silent_seen += 1;
                true
            } else {
                false
            }
        };
        if silent {
            self.bump();
            std::future::pending::<()>().await;
        }
        let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
            return;
        };
        let (sender, mut commands) = mpsc::unbounded_channel();
        let (index, script) = {
            let mut inner = self.inner.lock().unwrap();
            let index = inner.connections.len();
            inner.connections.push(Connection {
                sender: Some(sender),
                received: Vec::new(),
                open: true,
            });
            (index, inner.scripts.pop_front().unwrap_or_default())
        };
        self.bump();
        for step in script {
            match step {
                WsStep::Message(message) => {
                    if socket.send(message).await.is_err() {
                        self.mark_closed(index);
                        return;
                    }
                }
                WsStep::Close => {
                    let _ = socket.close(None).await;
                    self.mark_closed(index);
                    return;
                }
            }
        }
        loop {
            tokio::select! {
                command = commands.recv() => {
                    match command {
                        Some(WsCommand::Send(message)) => {
                            if socket.send(message).await.is_err() {
                                break;
                            }
                        }
                        Some(WsCommand::Close) | None => {
                            let _ = socket.close(None).await;
                            break;
                        }
                    }
                }
                message = socket.next() => {
                    match message {
                        Some(Ok(Message::Text(text))) => {
                            self.record(index, WsReceived::Text(text.as_str().to_string()));
                        }
                        Some(Ok(Message::Binary(bytes))) => {
                            self.record(index, WsReceived::Binary(bytes.to_vec()));
                        }
                        Some(Ok(Message::Pong(bytes))) => {
                            self.record(index, WsReceived::Pong(bytes.to_vec()));
                        }
                        Some(Ok(Message::Close(_))) => {
                            self.record(index, WsReceived::Close);
                            break;
                        }
                        Some(Ok(_)) => {}
                        Some(Err(_)) | None => break,
                    }
                }
            }
        }
        self.mark_closed(index);
    }

    fn record(&self, index: usize, received: WsReceived) {
        {
            let mut inner = self.inner.lock().unwrap();
            inner.connections[index].received.push(received);
        }
        self.bump();
    }

    fn mark_closed(&self, index: usize) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(connection) = inner.connections.get_mut(index) {
            connection.open = false;
            connection.sender = None;
        }
        drop(inner);
        self.bump();
    }
}
