//! Writing and removing the 0600 local daemon information file.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pasokon_core::{CoreError, ErrorCode};
use serde::{Deserialize, Serialize};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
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
    let path = dir.join(FILE_NAME);
    let (temp, mut file) = open_temp(dir)?;
    let written = write_and_sync(&mut file, &json);
    drop(file);
    let result = match written {
        Ok(()) => match std::fs::rename(&temp, &path) {
            Ok(()) => {
                let _ = sync_folder(dir);
                Ok(())
            }
            Err(_) => Err(write_failed()),
        },
        Err(error) => Err(error),
    };
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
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

fn open_temp(parent: &Path) -> Result<(PathBuf, File), CoreError> {
    for _ in 0..32 {
        let number = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".daemon.tmp-{}-{number}", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let permissions = std::fs::Permissions::from_mode(0o600);
                    if file.set_permissions(permissions).is_err() {
                        let _ = std::fs::remove_file(&path);
                        return Err(write_failed());
                    }
                }
                return Ok((path, file));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(write_failed()),
        }
    }
    Err(write_failed())
}

fn write_and_sync(file: &mut File, bytes: &[u8]) -> Result<(), CoreError> {
    file.write_all(bytes).map_err(|_| write_failed())?;
    file.sync_all().map_err(|_| write_failed())
}

fn sync_folder(parent: &Path) -> Result<(), CoreError> {
    let folder = File::open(parent).map_err(|_| write_failed())?;
    folder.sync_all().map_err(|_| write_failed())
}

fn write_failed() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The daemon information could not be written.",
    )
}
