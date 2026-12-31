//! Reading the daemon's `mcp.json` tool mode file.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{Mode as OpenMode, OFlags, open};
use rustix::process::geteuid;
use serde_json::Value;

use crate::daemon::process::mcp_file;
use crate::daemon::process::resolve_data_dir;
use crate::mcp::Mode;

const FILE_NAME: &str = "mcp.json";
const MAX_FILE_BYTES: u64 = 1024;

/// Reads the tool mode from the default data folder, `codemode` when unknown.
pub fn read() -> Mode {
    match resolve_data_dir(None) {
        Ok(dir) => read_in(&dir),
        Err(_) => Mode::CodeMode,
    }
}

/// Reads the tool mode from an explicit data folder, `codemode` when unknown.
pub fn read_in(dir: &Path) -> Mode {
    let path = dir.join(FILE_NAME);
    let fd = match open(
        &path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        OpenMode::empty(),
    ) {
        Ok(fd) => fd,
        Err(_) => return Mode::CodeMode,
    };
    let mut file = File::from(fd);
    let metadata = match file.metadata() {
        Ok(metadata) => metadata,
        Err(_) => return Mode::CodeMode,
    };
    if !metadata.is_file()
        || metadata.uid() != geteuid().as_raw()
        || metadata.mode() & 0o077 != 0
        || metadata.len() > MAX_FILE_BYTES
    {
        return Mode::CodeMode;
    }
    let mut bytes = Vec::new();
    if file
        .by_ref()
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_FILE_BYTES
    {
        return Mode::CodeMode;
    }
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Mode {
    let value: Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(_) => return Mode::CodeMode,
    };
    let object = match value.as_object() {
        Some(object) => object,
        None => return Mode::CodeMode,
    };
    let word = match object.get("mode").and_then(Value::as_str) {
        Some(word) => word,
        None => return Mode::CodeMode,
    };
    match mcp_file::parse(word) {
        Some(mode) => mode,
        None => Mode::CodeMode,
    }
}
