use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

struct Needle {
    bytes: Vec<u8>,
    remaining: usize,
}

pub struct ReplyProxy {
    pub addr: SocketAddr,
    drop_next: Arc<AtomicBool>,
    hold: Arc<watch::Sender<bool>>,
    needle: Arc<Mutex<Option<Needle>>>,
    captured: Arc<Mutex<Vec<u8>>>,
}

impl ReplyProxy {
    pub async fn start(upstream: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind proxy");
        let addr = listener.local_addr().expect("proxy address");
        let drop_next = Arc::new(AtomicBool::new(false));
        let (hold_tx, _) = watch::channel(false);
        let hold = Arc::new(hold_tx);
        let needle = Arc::new(Mutex::new(None));
        let captured = Arc::new(Mutex::new(Vec::new()));
        let accept_drop = Arc::clone(&drop_next);
        let accept_hold = Arc::clone(&hold);
        let accept_needle = Arc::clone(&needle);
        let accept_captured = Arc::clone(&captured);
        tokio::spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else {
                    return;
                };
                let Ok(server) = TcpStream::connect(upstream).await else {
                    return;
                };
                let flag = Arc::clone(&accept_drop);
                let hold = Arc::clone(&accept_hold);
                let needle = Arc::clone(&accept_needle);
                let captured = Arc::clone(&accept_captured);
                tokio::spawn(async move {
                    let (mut client_read, mut client_write) = client.into_split();
                    let (mut server_read, mut server_write) = server.into_split();
                    let hold_for_up = Arc::clone(&hold);
                    let up = async move {
                        let mut buf = vec![0u8; 64 * 1024];
                        let mut tail = Vec::new();
                        loop {
                            match client_read.read(&mut buf).await {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    if let Ok(mut guard) = captured.lock() {
                                        guard.extend_from_slice(&buf[..n]);
                                    }
                                    let matched = needle_match(&needle, &mut tail, &buf[..n]);
                                    if matched {
                                        hold_for_up.send_replace(true);
                                    }
                                    if server_write.write_all(&buf[..n]).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                        let _ = server_write.shutdown().await;
                    };
                    let down = async move {
                        let mut receiver = hold.subscribe();
                        let mut buf = vec![0u8; 64 * 1024];
                        loop {
                            match server_read.read(&mut buf).await {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    let mut held = *receiver.borrow();
                                    while held {
                                        if receiver.changed().await.is_err() {
                                            return;
                                        }
                                        held = *receiver.borrow();
                                    }
                                    if flag.swap(false, Ordering::SeqCst) {
                                        return;
                                    }
                                    if client_write.write_all(&buf[..n]).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    };
                    tokio::select! {
                        _ = up => {}
                        _ = down => {}
                    }
                });
            }
        });
        Self {
            addr,
            drop_next,
            hold,
            needle,
            captured,
        }
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn drop_next_reply(&self) {
        self.drop_next.store(true, Ordering::SeqCst);
    }

    pub fn hold_replies(&self, hold: bool) {
        self.hold.send_replace(hold);
    }

    pub fn hold_after_request(&self, needle: &[u8]) {
        self.hold_after_request_occurrence(needle, 1);
    }

    pub fn hold_after_request_occurrence(&self, needle: &[u8], occurrence: usize) {
        *self.needle.lock().expect("needle lock") = Some(Needle {
            bytes: needle.to_vec(),
            remaining: occurrence.saturating_sub(1),
        });
    }

    pub fn captured(&self) -> Vec<u8> {
        self.captured.lock().expect("captured lock").clone()
    }

    pub fn clear_captured(&self) {
        self.captured.lock().expect("captured lock").clear();
    }
}

fn needle_match(needle: &Mutex<Option<Needle>>, tail: &mut Vec<u8>, chunk: &[u8]) -> bool {
    let mut guard = match needle.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let Some(needle) = guard.as_mut() else {
        return false;
    };
    let keep = needle.bytes.len().saturating_sub(1);
    let mut combined = std::mem::take(tail);
    combined.extend_from_slice(chunk);
    let matched = combined
        .windows(needle.bytes.len())
        .any(|window| window == needle.bytes.as_slice());
    if matched {
        if needle.remaining == 0 {
            *guard = None;
            let start = combined.len().saturating_sub(keep);
            *tail = combined[start..].to_vec();
            return true;
        }
        needle.remaining -= 1;
    }
    let start = combined.len().saturating_sub(keep);
    *tail = combined[start..].to_vec();
    false
}
