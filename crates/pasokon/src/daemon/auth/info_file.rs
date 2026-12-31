//! Writing and removing the 0600 local daemon information file.

use std::path::Path;

use pasokon_core::{CoreError, ErrorCode};
use serde::{Deserialize, Serialize};

use crate::daemon::atomic_file;

const FILE_NAME: &str = "daemon.json";

/// The information local clients may read, with the agent token only.
#[derive(Serialize)]
pub(crate) struct DaemonInfo<'a> {
    pub(crate) port: u16,
    pub(crate) pid: u32,
    pub(crate) version: &'a str,
    pub(crate) protocol: u32,
    pub(crate) token: &'a str,
}

/// Writes `daemon.json` atomically with mode 0600.
pub(crate) fn write(dir: &Path, info: &DaemonInfo<'_>) -> Result<(), CoreError> {
    let json = serde_json::to_vec(info).map_err(|_| write_failed())?;
    atomic_file::write(dir, FILE_NAME, &json).map_err(|_| write_failed())
}

/// Deletes `daemon.json`, ignoring a missing file.
pub(crate) fn remove(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FILE_NAME));
}

/// Deletes `daemon.json` only when it still holds the given process id.
pub(crate) fn remove_if_pid(dir: &Path, pid: u32) {
    let path = dir.join(FILE_NAME);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => return,
    };
    let stored: StoredPid = match serde_json::from_str(&text) {
        Ok(stored) => stored,
        Err(_) => return,
    };
    if stored.pid == pid {
        let _ = std::fs::remove_file(&path);
    }
}

#[derive(Deserialize)]
struct StoredPid {
    pid: u32,
}

fn write_failed() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The daemon information could not be written.",
    )
}
