//! Finding and reading the daemon information file.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{Mode, OFlags, open};
use rustix::process::{Pid, geteuid, test_kill_process};
use serde::Deserialize;
use serde_json::Value;

use super::error::ClientError;
use crate::daemon::process::resolve_data_dir;

const FILE_NAME: &str = "daemon.json";
const MAX_FILE_BYTES: u64 = 16 * 1024;
const PROTOCOL: u32 = 1;

/// The information in a valid `daemon.json`.
#[derive(Clone, PartialEq, Eq)]
pub struct DaemonInfo {
    /// The loopback port.
    pub port: u16,
    /// The daemon process id.
    pub pid: u32,
    /// The daemon version text.
    pub version: String,
    /// The agent bearer token.
    pub token: String,
}

impl fmt::Debug for DaemonInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DaemonInfo")
            .field("port", &self.port)
            .field("pid", &self.pid)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// Reads `daemon.json` from the default data folder.
pub fn read() -> Result<DaemonInfo, ClientError> {
    let dir = resolve_data_dir(None).map_err(|_| unreadable())?;
    read_in(&dir)
}

/// Reads `daemon.json` from an explicit data folder.
pub fn read_in(dir: &Path) -> Result<DaemonInfo, ClientError> {
    let path = dir.join(FILE_NAME);
    let fd = match open(
        &path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR) => {
            return Err(not_running());
        }
        Err(_) => return Err(unreadable()),
    };
    let mut file = File::from(fd);
    let metadata = file.metadata().map_err(|_| unreadable())?;
    if !metadata.is_file()
        || metadata.uid() != geteuid().as_raw()
        || metadata.mode() & 0o077 != 0
        || metadata.len() > MAX_FILE_BYTES
    {
        return Err(unreadable());
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unreadable())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(unreadable());
    }
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Result<DaemonInfo, ClientError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| unreadable())?;
    let object = value.as_object().ok_or_else(unreadable)?;
    match object.get("protocol") {
        Some(protocol) if protocol.as_u64() == Some(u64::from(PROTOCOL)) => {}
        Some(_) => return Err(version_mismatch()),
        None => return Err(unreadable()),
    }
    let fields: Fields = serde_json::from_value(value).map_err(|_| unreadable())?;
    if !pid_alive(fields.pid) {
        return Err(not_running());
    }
    Ok(DaemonInfo {
        port: fields.port,
        pid: fields.pid,
        version: fields.version,
        token: fields.token,
    })
}

#[derive(Deserialize)]
struct Fields {
    port: u16,
    pid: u32,
    version: String,
    token: String,
}

fn pid_alive(pid: u32) -> bool {
    let raw = match i32::try_from(pid) {
        Ok(raw) => raw,
        Err(_) => return false,
    };
    let Some(pid) = Pid::from_raw(raw) else {
        return false;
    };
    test_kill_process(pid).is_ok()
}

fn not_running() -> ClientError {
    ClientError::new(
        "daemon_not_running",
        "The pasokon service is not running. Open Orca with the pasokon plugin on.",
    )
}

fn unreadable() -> ClientError {
    ClientError::new(
        "backend_failed",
        "The service information could not be read.",
    )
}

fn version_mismatch() -> ClientError {
    ClientError::new(
        "version_mismatch",
        "The pasokon command and the running service do not match. Update pasokon, then restart Orca.",
    )
}
