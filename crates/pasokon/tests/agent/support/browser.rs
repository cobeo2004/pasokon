use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::Harness;
use super::grpc_web::{self, GrpcWebServer};

pub fn answers(harness: &Harness, answers: Vec<Value>) {
    let queue: VecDeque<Vec<u8>> = answers
        .into_iter()
        .map(|value| serde_json::to_vec(&value).expect("answer json"))
        .collect();
    raw_answers(harness, queue.into_iter().collect());
}

pub fn raw_answers(harness: &Harness, answers: Vec<Vec<u8>>) {
    let queue = Arc::new(Mutex::new(VecDeque::from(answers)));
    super::calls::script(harness, move |line| {
        assert!(
            line.contains("def main"),
            "helper program must be the command"
        );
        let next = queue.lock().ok()?.pop_front()?;
        Some((0, next, Vec::new()))
    });
}

pub fn start_event(pid: u32) -> Vec<u8> {
    let mut start = Vec::new();
    grpc_web::field_varint(&mut start, 1, u64::from(pid));
    let mut event = Vec::new();
    grpc_web::field_msg(&mut event, 1, &start);
    let mut response = Vec::new();
    grpc_web::field_msg(&mut response, 1, &event);
    response
}

pub fn data_event(offset: u64, stdout: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    grpc_web::field_varint(&mut data, 1, offset);
    grpc_web::field_bytes(&mut data, 2, stdout);
    let mut event = Vec::new();
    grpc_web::field_msg(&mut event, 2, &data);
    let mut response = Vec::new();
    grpc_web::field_msg(&mut response, 1, &event);
    response
}

pub fn end_event(code: Option<i32>) -> Vec<u8> {
    let mut end = Vec::new();
    if let Some(code) = code {
        grpc_web::field_varint(&mut end, 1, code as u64);
    }
    let mut event = Vec::new();
    grpc_web::field_msg(&mut event, 3, &end);
    let mut response = Vec::new();
    grpc_web::field_msg(&mut response, 1, &event);
    response
}

fn read_varint(data: &[u8], index: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *data.get(*index)?;
        *index += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
}

pub fn field_bytes(data: &[u8], wanted: u64) -> Option<&[u8]> {
    let mut index = 0usize;
    while index < data.len() {
        let key = read_varint(data, &mut index)?;
        let field = key >> 3;
        match key & 7 {
            0 => {
                read_varint(data, &mut index)?;
            }
            1 => index = index.checked_add(8)?,
            2 => {
                let len = read_varint(data, &mut index)? as usize;
                let end = index.checked_add(len)?;
                if end > data.len() {
                    return None;
                }
                if field == wanted {
                    return Some(&data[index..end]);
                }
                index = end;
            }
            5 => index = index.checked_add(4)?,
            _ => return None,
        }
    }
    None
}

pub struct HeldHelper {
    _server: GrpcWebServer,
    pub starts: Arc<Mutex<Vec<Vec<u8>>>>,
    pub closes: Arc<AtomicUsize>,
    pub signals: Arc<Mutex<Vec<Vec<u8>>>>,
    url: String,
}

impl HeldHelper {
    pub async fn start() -> Self {
        let starts = Arc::new(Mutex::new(Vec::new()));
        let closes = Arc::new(AtomicUsize::new(0));
        let signals = Arc::new(Mutex::new(Vec::new()));
        let (starts_c, closes_c, signals_c) = (
            Arc::clone(&starts),
            Arc::clone(&closes),
            Arc::clone(&signals),
        );
        let server = GrpcWebServer::start(move |path, payload| {
            if path.ends_with("/StartProcess") {
                starts_c.lock().unwrap().push(payload.to_vec());
                return grpc_web::Reply::held(vec![start_event(4242)]);
            }
            if path.ends_with("/SendInput") {
                return grpc_web::Reply::ok(vec![Vec::new()]);
            }
            if path.ends_with("/CloseStdin") {
                closes_c.fetch_add(1, Ordering::SeqCst);
                return grpc_web::Reply::ok(vec![Vec::new()]);
            }
            if path.ends_with("/SignalProcess") {
                signals_c.lock().unwrap().push(payload.to_vec());
                return grpc_web::Reply::ok(vec![Vec::new()]);
            }
            grpc_web::Reply::error(12)
        })
        .await;
        let url = server.url();
        Self {
            _server: server,
            starts,
            closes,
            signals,
            url,
        }
    }

    pub fn url(&self) -> String {
        self.url.clone()
    }

    pub fn addr(&self) -> std::net::SocketAddr {
        self._server.addr
    }

    pub fn start_count(&self) -> usize {
        self.starts.lock().unwrap().len()
    }

    pub fn signal_count(&self) -> usize {
        self.signals.lock().unwrap().len()
    }

    pub fn tag(&self) -> Option<String> {
        let starts = self.starts.lock().unwrap();
        let first = starts.first()?;
        let tag = field_bytes(first, 3)?;
        std::str::from_utf8(tag).ok().map(str::to_string)
    }
}
