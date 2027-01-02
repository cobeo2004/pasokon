//! Reading `.pasokon.json` from the top of the workspace without following links.

use std::ffi::OsString;
use std::fmt;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::UNIX_EPOCH;

use pasokon_core::{CoreError, ErrorCode, MAX_MANIFEST_BYTES, Manifest, parse_manifest};

use super::errors;
use crate::daemon::desktop::files::host_dir;

pub(crate) const UNREADABLE: &str = "The .pasokon.json of this project could not be read.";
pub(crate) const INVALID_PREFIX: &str = ".pasokon.json is not valid: ";

pub(crate) enum Problem {
    Unreadable,
    Invalid(Vec<String>),
}

impl Problem {
    pub(crate) fn details(&self) -> Vec<String> {
        match self {
            Self::Unreadable => vec![UNREADABLE.to_string()],
            Self::Invalid(details) => details.clone(),
        }
    }

    pub(crate) fn core_error(&self) -> CoreError {
        match self {
            Self::Unreadable => errors::manifest_unreadable(),
            Self::Invalid(details) => errors::manifest_invalid_list(details),
        }
    }
}

pub(crate) async fn read_detailed(root: &Path) -> Result<Option<Manifest>, Problem> {
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || read_blocking(&root))
        .await
        .map_err(|_| Problem::Unreadable)?
}

fn read_blocking(root: &Path) -> Result<Option<Manifest>, Problem> {
    let parts = [OsString::from(".pasokon.json")];
    let (file, size, _exec) = match host_dir::open_file(root, &parts) {
        Ok(opened) => opened,
        Err(error) if error.code == ErrorCode::InvalidInput => return Ok(None),
        Err(_) => return Err(Problem::Unreadable),
    };
    if size > MAX_MANIFEST_BYTES {
        return Err(Problem::Unreadable);
    }
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| Problem::Unreadable)?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(Problem::Unreadable);
    }
    match parse_manifest(&bytes) {
        Ok(manifest) => Ok(Some(manifest)),
        Err(details) => Err(Problem::Invalid(details)),
    }
}

/// One file fingerprint for the watcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    size: u64,
    mtime_sec: i64,
    mtime_nsec: i64,
    inode: u64,
}

/// What the watcher last saw at `.pasokon.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WatchKey {
    Missing,
    Unreadable,
    File(Stamp),
}

/// What one watch look found.
pub(crate) enum WatchValue {
    Unchanged,
    Missing,
    Unreadable,
    Invalid(Vec<String>),
    Ok(Manifest),
}

impl fmt::Debug for WatchValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WatchValue([private])")
    }
}

/// Looks at `.pasokon.json` and reads it only when its stamp differs.
pub(crate) fn watch_blocking(root: &Path, previous: Option<WatchKey>) -> (WatchKey, WatchValue) {
    // A folder that is gone or not a folder keeps the last view.
    match std::fs::symlink_metadata(root) {
        Ok(meta) if meta.is_dir() => {}
        _ => {
            let key = previous.unwrap_or(WatchKey::Missing);
            return (key, WatchValue::Unchanged);
        }
    }
    #[cfg(feature = "testing")]
    crate::daemon::desktop::files::run_host_read_hook(&root.join(".pasokon.json"));
    let parts = [OsString::from(".pasokon.json")];
    let (file, _size, _exec) = match host_dir::open_file(root, &parts) {
        Ok(opened) => opened,
        Err(error) if error.code == ErrorCode::InvalidInput => {
            let key = WatchKey::Missing;
            let value = if previous == Some(key) {
                WatchValue::Unchanged
            } else {
                WatchValue::Missing
            };
            return (key, value);
        }
        Err(_) => {
            let key = WatchKey::Unreadable;
            let value = if previous == Some(key) {
                WatchValue::Unchanged
            } else {
                WatchValue::Unreadable
            };
            return (key, value);
        }
    };
    let Ok(meta) = file.metadata() else {
        return (WatchKey::Unreadable, WatchValue::Unreadable);
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let (mtime_sec, mtime_nsec) = match modified {
        Some(duration) => (
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
            i64::from(duration.subsec_nanos()),
        ),
        None => (0, 0),
    };
    let stamp = Stamp {
        size: meta.len(),
        mtime_sec,
        mtime_nsec,
        inode: meta.ino(),
    };
    let key = WatchKey::File(stamp);
    if previous == Some(key) {
        return (key, WatchValue::Unchanged);
    }
    if stamp.size > MAX_MANIFEST_BYTES {
        return (key, WatchValue::Unreadable);
    }
    let mut bytes = Vec::new();
    if file
        .take(MAX_MANIFEST_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_MANIFEST_BYTES
    {
        return (key, WatchValue::Unreadable);
    }
    match parse_manifest(&bytes) {
        Ok(manifest) => (key, WatchValue::Ok(manifest)),
        Err(details) => (key, WatchValue::Invalid(details)),
    }
}
