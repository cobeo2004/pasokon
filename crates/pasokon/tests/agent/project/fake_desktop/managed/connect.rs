//! Attaching to a long-running process in the fake desktop.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::net::tcp::OwnedWriteHalf;

use super::super::{Inner, http};
use super::{Chunk, EndInfo, SubMsg};
use crate::support::grpc_web::{field_bytes, field_msg, field_varint};

pub(super) fn start_event(pid: u32, tag: &str, scrollback_start: u64, output_end: u64) -> Vec<u8> {
    let mut start = Vec::new();
    field_varint(&mut start, 1, u64::from(pid));
    if !tag.is_empty() {
        field_bytes(&mut start, 2, tag.as_bytes());
    }
    if scrollback_start > 0 {
        field_varint(&mut start, 4, scrollback_start);
    }
    if output_end > 0 {
        field_varint(&mut start, 5, output_end);
    }
    let mut event = Vec::new();
    field_msg(&mut event, 1, &start);
    let mut message = Vec::new();
    field_msg(&mut message, 1, &event);
    message
}

pub(super) fn data_msg(offset: u64, kind: u8, bytes: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    field_varint(&mut data, 1, offset);
    if kind == 0 {
        field_bytes(&mut data, 2, bytes);
    } else {
        field_bytes(&mut data, 3, bytes);
    }
    let mut event = Vec::new();
    field_msg(&mut event, 2, &data);
    let mut message = Vec::new();
    field_msg(&mut message, 1, &event);
    message
}

pub(super) fn end_msg(end: &EndInfo) -> Vec<u8> {
    let mut message = Vec::new();
    if let Some(code) = end.exit_code {
        field_varint(&mut message, 1, code as u64);
    }
    if let Some(signal) = end.signal {
        field_varint(&mut message, 2, signal as u64);
        field_varint(&mut message, 7, signal as u64);
        let name = super::signal_name(signal);
        if !name.is_empty() {
            field_bytes(&mut message, 8, name.as_bytes());
        }
    }
    if end.timed_out {
        field_varint(&mut message, 3, 1);
    }
    if let Some(error) = end.error.as_deref() {
        field_bytes(&mut message, 4, error.as_bytes());
    }
    let mut event = Vec::new();
    field_msg(&mut event, 3, &message);
    let mut answer = Vec::new();
    field_msg(&mut answer, 1, &event);
    answer
}

pub(crate) async fn connect(
    inner: Arc<Inner>,
    mut write: OwnedWriteHalf,
    payload: &[u8],
) -> std::io::Result<()> {
    let fields = http::parse_fields(payload);
    let Some(selector) = http::value_bytes(&fields, 1) else {
        return Ok(());
    };
    let selector = http::parse_fields(selector);
    let Some(proc) = inner.managed.find(&selector) else {
        return Ok(());
    };
    let replay_bytes = http::value_varint(&fields, 2).unwrap_or(0);
    let replay_from = http::value_varint(&fields, 3);
    let snapshot = {
        let state = proc.lock();
        let output_end = state.output_end;
        let scrollback_start = state.scrollback_start;
        let start_offset = match replay_from {
            Some(offset) => offset.max(scrollback_start),
            None if replay_bytes > 0 => output_end
                .saturating_sub(replay_bytes)
                .max(scrollback_start),
            None => output_end,
        };
        let mut chunks = Vec::new();
        for chunk in &state.chunks {
            if chunk.offset + chunk.data.len() as u64 > start_offset && chunk.offset < output_end {
                chunks.push(chunk.clone());
            }
        }
        let end = state.end.clone();
        let running = state.running;
        (
            start_offset,
            output_end,
            scrollback_start,
            chunks,
            end,
            running,
        )
    };
    let (start_offset, output_end, scrollback_start, chunks, end, running) = snapshot;
    http::stream_headers(&mut write).await?;
    if http::stream_message(
        &mut write,
        &start_event(proc.pid, &proc.tag, scrollback_start, output_end),
    )
    .await
    .is_err()
    {
        return Ok(());
    }
    if inner.managed.hang_attach.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_secs(60)).await;
        return Ok(());
    }
    let mut sent = start_offset;
    for chunk in chunks {
        let (offset, data) = slice_chunk(&chunk, sent, output_end);
        if data.is_empty() {
            continue;
        }
        if http::stream_message(&mut write, &data_msg(offset, chunk.kind, data))
            .await
            .is_err()
        {
            return Ok(());
        }
        sent = offset + data.len() as u64;
    }
    if let Some(end) = end {
        let _ = http::stream_message(&mut write, &end_msg(&end)).await;
        let _ = http::stream_end(&mut write).await;
        return Ok(());
    }
    if !running {
        return Ok(());
    }
    let (_tx, mut sub_rx) = proc.subscribe();
    while let Some(message) = sub_rx.recv().await {
        match message {
            SubMsg::Data(chunk) => {
                let (offset, data) = slice_chunk(&chunk, sent, u64::MAX);
                if data.is_empty() {
                    continue;
                }
                if http::stream_message(&mut write, &data_msg(offset, chunk.kind, data))
                    .await
                    .is_err()
                {
                    break;
                }
                sent = offset + data.len() as u64;
            }
            SubMsg::End(end) => {
                let _ = http::stream_message(&mut write, &end_msg(&end)).await;
                let _ = http::stream_end(&mut write).await;
                break;
            }
        }
    }
    Ok(())
}

fn slice_chunk(chunk: &Chunk, sent: u64, limit: u64) -> (u64, &[u8]) {
    let start = if chunk.offset < sent {
        (sent - chunk.offset) as usize
    } else {
        0
    };
    if start >= chunk.data.len() {
        return (chunk.offset + chunk.data.len() as u64, &[]);
    }
    let offset = chunk.offset + start as u64;
    let max = limit.saturating_sub(offset) as usize;
    let data = &chunk.data[start..];
    let data = if data.len() > max { &data[..max] } else { data };
    (offset, data)
}
