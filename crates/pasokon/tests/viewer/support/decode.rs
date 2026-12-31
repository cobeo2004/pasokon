//! Small protobuf reader and writer for the fake viewer front.
#![allow(dead_code)]
use crate::support::grpc_web::{field_bytes, field_msg, field_varint};
#[derive(Clone, Debug)]
pub enum Wire {
    Varint(u64),
    Fixed64([u8; 8]),
    Bytes(Vec<u8>),
    Fixed32([u8; 4]),
}
#[derive(Clone, Debug, Default)]
pub struct Fields {
    entries: Vec<(u32, Wire)>,
}
impl Fields {
    pub fn parse(mut data: &[u8]) -> Self {
        let mut entries = Vec::new();
        while !data.is_empty() {
            let Some((key, rest)) = varint(data) else {
                break;
            };
            data = rest;
            let field = (key >> 3) as u32;
            match key & 7 {
                0 => {
                    let Some((value, rest)) = varint(data) else {
                        break;
                    };
                    data = rest;
                    entries.push((field, Wire::Varint(value)));
                }
                1 => {
                    if data.len() < 8 {
                        break;
                    }
                    let mut bytes = [0u8; 8];
                    bytes.copy_from_slice(&data[..8]);
                    data = &data[8..];
                    entries.push((field, Wire::Fixed64(bytes)));
                }
                2 => {
                    let Some((len, rest)) = varint(data) else {
                        break;
                    };
                    let len = len as usize;
                    if rest.len() < len {
                        break;
                    }
                    entries.push((field, Wire::Bytes(rest[..len].to_vec())));
                    data = &rest[len..];
                }
                5 => {
                    if data.len() < 4 {
                        break;
                    }
                    let mut bytes = [0u8; 4];
                    bytes.copy_from_slice(&data[..4]);
                    data = &data[4..];
                    entries.push((field, Wire::Fixed32(bytes)));
                }
                _ => break,
            }
        }
        Self { entries }
    }
    pub fn varint(&self, field: u32) -> Option<u64> {
        self.entries
            .iter()
            .find_map(|(f, wire)| match (f == &field, wire) {
                (true, Wire::Varint(value)) => Some(*value),
                _ => None,
            })
    }
    pub fn all_varints(&self, field: u32) -> Vec<u64> {
        self.entries
            .iter()
            .filter_map(|(f, wire)| match (f == &field, wire) {
                (true, Wire::Varint(value)) => Some(*value),
                _ => None,
            })
            .collect()
    }
    pub fn bytes(&self, field: u32) -> Option<&[u8]> {
        self.entries
            .iter()
            .find_map(|(f, wire)| match (f == &field, wire) {
                (true, Wire::Bytes(value)) => Some(value.as_slice()),
                _ => None,
            })
    }
    pub fn all_bytes(&self, field: u32) -> Vec<&[u8]> {
        self.entries
            .iter()
            .filter_map(|(f, wire)| match (f == &field, wire) {
                (true, Wire::Bytes(value)) => Some(value.as_slice()),
                _ => None,
            })
            .collect()
    }
    pub fn double(&self, field: u32) -> Option<f64> {
        self.entries
            .iter()
            .find_map(|(f, wire)| match (f == &field, wire) {
                (true, Wire::Fixed64(bytes)) => Some(f64::from_le_bytes(*bytes)),
                _ => None,
            })
    }
    pub fn message(&self, field: u32) -> Option<Fields> {
        self.bytes(field).map(Fields::parse)
    }
    pub fn values(&self, field: u32) -> Vec<u64> {
        let mut values = self.all_varints(field);
        for bytes in self.all_bytes(field) {
            let mut data = bytes;
            while let Some((value, rest)) = varint(data) {
                values.push(value);
                data = rest;
            }
        }
        values
    }
}
fn varint(data: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0u64;
    let mut shift = 0u32;
    for (index, byte) in data.iter().enumerate() {
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, &data[index + 1..]));
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
    None
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenReq {
    pub display_id: String,
    pub codecs: Vec<u64>,
    pub max_fps: u64,
    pub max_dimension: u64,
    pub bitrate_kbps: u64,
    pub policy: u64,
    pub ticket_ttl_seconds: u64,
    pub audio: bool,
    pub prefer_quic: bool,
    pub disable_video: bool,
}
pub fn decode_open(req: &[u8]) -> OpenReq {
    let fields = Fields::parse(req);
    let display_id = fields
        .message(1)
        .and_then(|target| {
            target
                .bytes(1)
                .map(|b| String::from_utf8_lossy(b).into_owned())
        })
        .unwrap_or_default();
    OpenReq {
        display_id,
        codecs: fields.values(2),
        max_fps: fields.varint(3).unwrap_or(0),
        max_dimension: fields.varint(4).unwrap_or(0),
        bitrate_kbps: fields.varint(5).unwrap_or(0),
        policy: fields.varint(6).unwrap_or(0),
        ticket_ttl_seconds: fields
            .message(8)
            .and_then(|duration| duration.varint(1))
            .unwrap_or(0),
        audio: fields.bytes(10).is_some(),
        prefer_quic: fields.varint(9).unwrap_or(0) != 0,
        disable_video: fields.varint(11).unwrap_or(0) != 0,
    }
}
pub fn encode_open_response(session: &str, ticket: &str, ws_path: &str, max_fps: u64) -> Vec<u8> {
    let mut out = Vec::new();
    field_bytes(&mut out, 1, session.as_bytes());
    field_bytes(&mut out, 2, ticket.as_bytes());
    field_bytes(&mut out, 4, ws_path.as_bytes());
    field_varint(&mut out, 6, 1);
    field_varint(&mut out, 7, max_fps);
    field_varint(&mut out, 13, 2);
    out
}
pub fn decode_session_request(req: &[u8]) -> String {
    Fields::parse(req)
        .bytes(1)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShotReq {
    pub format: u64,
    pub quality: u64,
    pub max_dimension: u64,
    pub include_cursor: bool,
    pub display_id: Option<String>,
}
pub fn decode_shot(req: &[u8]) -> ShotReq {
    let fields = Fields::parse(req);
    ShotReq {
        format: fields.varint(4).unwrap_or(0),
        quality: fields.varint(5).unwrap_or(0),
        max_dimension: fields.varint(6).unwrap_or(0),
        include_cursor: fields.varint(7).unwrap_or(0) != 0,
        display_id: fields
            .bytes(1)
            .map(|b| String::from_utf8_lossy(b).into_owned()),
    }
}
pub fn encode_shot_response(bytes: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut size = Vec::new();
    field_varint(&mut size, 1, u64::from(width));
    field_varint(&mut size, 2, u64::from(height));
    let mut out = Vec::new();
    field_bytes(&mut out, 1, bytes);
    field_varint(&mut out, 2, 2);
    field_msg(&mut out, 3, &size);
    out
}
pub fn encode_displays(width: f64, height: f64) -> Vec<u8> {
    let mut rect = Vec::new();
    field_fixed64(&mut rect, 1, 0.0);
    field_fixed64(&mut rect, 2, 0.0);
    field_fixed64(&mut rect, 3, width);
    field_fixed64(&mut rect, 4, height);
    let mut display = Vec::new();
    field_bytes(&mut display, 1, b"primary");
    field_bytes(&mut display, 2, b"Fake Display");
    field_varint(&mut display, 3, 1);
    field_msg(&mut display, 4, &rect);
    let mut out = Vec::new();
    field_msg(&mut out, 1, &display);
    out
}
fn field_fixed64(out: &mut Vec<u8>, field: u32, value: f64) {
    crate::support::grpc_web::varint(out, (u64::from(field) << 3) | 1);
    out.extend_from_slice(&value.to_le_bytes());
}
