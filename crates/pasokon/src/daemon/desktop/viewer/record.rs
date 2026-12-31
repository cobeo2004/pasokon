//! Writing one viewer record: two lengths, a JSON header and a payload.

use serde::Serialize;

use super::agent::ActionOut;

/// Why a viewer ended.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EndWhy {
    SpaceStopped,
    StreamFailed,
    Replaced,
    Closing,
}

/// A record header in the stream format.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Header<'a> {
    Opened {
        #[serde(rename = "viewerId")]
        viewer_id: &'a str,
    },
    Frame {
        epoch: u64,
        codec: &'a str,
        key: bool,
        width: u32,
        height: u32,
        #[serde(rename = "timestampUs")]
        timestamp_us: u64,
    },
    Ended {
        why: EndWhy,
    },
    Agent {
        actions: &'a [ActionOut],
    },
}

/// Encodes one record with its two big-endian length prefixes.
pub(crate) fn encode(header: &Header<'_>, payload: &[u8]) -> Vec<u8> {
    let header_bytes = serde_json::to_vec(header).unwrap_or_default();
    let mut out = Vec::with_capacity(8 + header_bytes.len() + payload.len());
    out.extend_from_slice(&(header_bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&header_bytes);
    out.extend_from_slice(payload);
    out
}

pub(crate) fn opened(viewer_id: &str) -> Vec<u8> {
    encode(&Header::Opened { viewer_id }, &[])
}

pub(crate) fn frame(
    epoch: u64,
    codec: &str,
    key: bool,
    width: u32,
    height: u32,
    timestamp_us: u64,
    payload: &[u8],
) -> Vec<u8> {
    encode(
        &Header::Frame {
            epoch,
            codec,
            key,
            width,
            height,
            timestamp_us,
        },
        payload,
    )
}

pub(crate) fn ended(why: EndWhy) -> Vec<u8> {
    encode(&Header::Ended { why }, &[])
}

pub(crate) fn agent(actions: &[ActionOut]) -> Vec<u8> {
    encode(&Header::Agent { actions }, &[])
}
