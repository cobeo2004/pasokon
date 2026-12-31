//! Clipboard protobuf helpers for the fake viewer front.

use super::decode::Fields;
use crate::support::grpc_web::{field_bytes, field_msg, field_varint};

pub(crate) fn decode_set_request(req: &[u8]) -> String {
    Fields::parse(req)
        .message(1)
        .and_then(|content| {
            content
                .bytes(1)
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        })
        .unwrap_or_default()
}

pub(crate) fn encode_get_response(text: Option<&str>) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(text) = text {
        let mut content = Vec::new();
        field_bytes(&mut content, 1, text.as_bytes());
        field_msg(&mut out, 1, &content);
    }
    field_varint(&mut out, 2, 1);
    out
}

pub(crate) fn encode_set_response(generation: u64) -> Vec<u8> {
    let mut out = Vec::new();
    field_varint(&mut out, 1, generation);
    out
}
