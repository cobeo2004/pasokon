//! The fake desktop's `Stat` for the synced marker.

use super::{Inner, http};
use crate::support::grpc_web::{field_bytes, field_msg, field_varint};

pub(super) fn stat(inner: &Inner, payload: &[u8]) -> Vec<u8> {
    let fields = http::parse_fields(payload);
    let path = http::value_str(&fields, 1).unwrap_or_default();
    let mut kind = 0u64;
    let mut size = 0u64;
    if let Some(mapped) = http::map_path(&inner.root, &path)
        && let Ok(metadata) = std::fs::symlink_metadata(&mapped)
    {
        let file_type = metadata.file_type();
        kind = if file_type.is_file() {
            1
        } else if file_type.is_dir() {
            2
        } else if file_type.is_symlink() {
            3
        } else {
            4
        };
        size = metadata.len();
    }
    let mut entry = Vec::new();
    if let Some(name) = path.rsplit('/').next() {
        field_bytes(&mut entry, 1, name.as_bytes());
    }
    field_bytes(&mut entry, 2, path.as_bytes());
    field_varint(&mut entry, 3, kind);
    field_varint(&mut entry, 4, size);
    let mut response = Vec::new();
    field_msg(&mut response, 1, &entry);
    response
}
