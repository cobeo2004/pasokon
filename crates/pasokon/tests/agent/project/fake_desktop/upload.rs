//! Resumable uploads stored in the guest's temporary `/workspace`.

use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::http;
use super::{Corrupt, HoldWhen, Inner};
use crate::support::grpc_web::{field_bytes, field_varint};

pub(crate) struct Upload {
    pub(super) path: String,
    pub(super) data: Vec<u8>,
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

pub(super) async fn begin(inner: &Arc<Inner>, payload: &[u8]) -> Vec<u8> {
    let fields = http::parse_fields(payload);
    let header = http::value_bytes(&fields, 1)
        .map(http::parse_fields)
        .unwrap_or_default();
    let path = http::value_str(&header, 1).unwrap_or_default();
    let mut id = http::value_str(&fields, 2).unwrap_or_default();
    if id.is_empty() {
        id = format!(
            "upload-{}",
            inner
                .next_pid
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        );
    }
    if let Some(hold) = inner.take_hold(&HoldWhen::Upload(path.clone())) {
        hold.entered.send_replace(true);
        let mut released = hold.released.clone();
        super::wait_flag(&mut released).await;
    }
    let received = {
        let mut uploads = inner.uploads.lock().expect("uploads");
        let upload = uploads.entry(id.clone()).or_insert_with(|| Upload {
            path,
            data: Vec::new(),
        });
        upload.data.len() as u64
    };
    let mut answer = Vec::new();
    field_bytes(&mut answer, 1, id.as_bytes());
    if received > 0 {
        field_varint(&mut answer, 2, received);
    }
    field_varint(&mut answer, 3, 4 * 1024 * 1024);
    answer
}

pub(super) fn chunk(inner: &Inner, payload: &[u8]) -> Vec<u8> {
    let fields = http::parse_fields(payload);
    let id = http::value_str(&fields, 1).unwrap_or_default();
    let offset = http::value_varint(&fields, 2).unwrap_or(0) as usize;
    let data = http::value_bytes(&fields, 3).unwrap_or(&[]);
    let mut received = 0u64;
    if let Ok(mut uploads) = inner.uploads.lock()
        && let Some(upload) = uploads.get_mut(&id)
    {
        if offset == upload.data.len() {
            upload.data.extend_from_slice(data);
        } else if offset < upload.data.len() {
            upload.data.truncate(offset);
            upload.data.extend_from_slice(data);
        }
        received = upload.data.len() as u64;
    }
    let mut answer = Vec::new();
    if received > 0 {
        field_varint(&mut answer, 1, received);
    }
    answer
}

pub(super) fn commit(inner: &Inner, payload: &[u8]) -> Vec<u8> {
    let fields = http::parse_fields(payload);
    let id = http::value_str(&fields, 1).unwrap_or_default();
    let upload = inner
        .uploads
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&id));
    let Some(upload) = upload else {
        return Vec::new();
    };
    let original = hex(&Sha256::digest(&upload.data));
    let mut data = upload.data.clone();
    if let Some(mode) = inner.corrupted(&upload.path) {
        match mode {
            Corrupt::Flip => {
                if !data.is_empty() {
                    let middle = data.len() / 2;
                    data[middle] ^= 1;
                }
            }
            Corrupt::Truncate => {
                let keep = data.len().saturating_sub(8);
                data.truncate(keep);
            }
        }
    }
    if let Some(path) = http::map_path(&inner.root, &upload.path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, &data);
    }
    if let Ok(mut uploaded) = inner.uploaded.lock() {
        uploaded.push(upload.path);
    }
    let mut answer = Vec::new();
    field_bytes(&mut answer, 2, original.as_bytes());
    answer
}

pub(super) fn abort(inner: &Inner, payload: &[u8]) {
    let fields = http::parse_fields(payload);
    let id = http::value_str(&fields, 1).unwrap_or_default();
    if let Ok(mut uploads) = inner.uploads.lock() {
        uploads.remove(&id);
    }
}
