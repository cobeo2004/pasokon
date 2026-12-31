//! Parsing one binary video packet from the media socket.

use serde::Deserialize;

const MAX_HEADER_BYTES: usize = 1024 * 1024;

/// One H.264 access unit from the media socket.
pub(crate) struct Packet {
    pub(crate) codec_epoch: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) timestamp_us: u64,
    pub(crate) key: bool,
    pub(crate) payload: Vec<u8>,
}

#[derive(Deserialize)]
struct Envelope {
    direction: String,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    #[serde(rename = "sequence")]
    _sequence: u64,
    codec_epoch: u64,
    width_px: u32,
    height_px: u32,
    capture_timestamp_us: u64,
    codec: String,
    keyframe: bool,
}

/// Parses a binary media message, skipping anything that is not H.264 video.
pub(crate) fn parse(bytes: &[u8]) -> Option<Packet> {
    if bytes.len() < 8 {
        return None;
    }
    let header_len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let payload_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if header_len > MAX_HEADER_BYTES {
        return None;
    }
    let header_end = 8usize.checked_add(header_len)?;
    let payload_end = header_end.checked_add(payload_len)?;
    if bytes.len() < payload_end {
        return None;
    }
    let envelope: Envelope = serde_json::from_slice(&bytes[8..header_end]).ok()?;
    if envelope.direction != "video" || envelope.message.codec != "h264" {
        return None;
    }
    let message = envelope.message;
    Some(Packet {
        codec_epoch: message.codec_epoch,
        width: message.width_px,
        height: message.height_px,
        timestamp_us: message.capture_timestamp_us,
        key: message.keyframe,
        payload: bytes[header_end..payload_end].to_vec(),
    })
}

/// Whether a media text message reports an error from the server.
pub(crate) fn is_error_text(text: &str) -> bool {
    matches!(
        serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|value| value
                .get("type")
                .and_then(serde_json::Value::as_str)
                .map(|kind| kind == "error")),
        Some(true)
    )
}
