//! Shared fakes and helpers for the viewer and person input tests.

pub mod agent;
pub mod clipboard;
pub mod decode;
pub mod front;
pub mod grpc;
#[allow(dead_code)]
#[path = "../../agent/support/grpc_web.rs"]
pub mod grpc_web;
pub mod harness;
pub mod input_decode;
pub mod media;
pub mod state;
pub mod stream;

pub fn video_packet(
    codec_epoch: u64,
    width: u32,
    height: u32,
    timestamp_us: u64,
    key: bool,
    payload: &[u8],
) -> Vec<u8> {
    let header = serde_json::json!({
        "direction": "video",
        "message": {
            "sequence": 1,
            "codec_epoch": codec_epoch,
            "width_px": width,
            "height_px": height,
            "capture_timestamp_us": timestamp_us,
            "codec": "h264",
            "keyframe": key,
        }
    })
    .to_string();
    let mut out = Vec::with_capacity(8 + header.len() + payload.len());
    out.extend_from_slice(&(header.len() as u32).to_be_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(payload);
    out
}
