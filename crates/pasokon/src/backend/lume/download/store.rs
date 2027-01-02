//! Bounded reads, hashing and atomic writes into our own folders.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use super::error::FetchError;
use super::files;
use super::pins;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

pub(crate) fn read_limited(path: &Path, limit: usize) -> Result<Option<Vec<u8>>, FetchError> {
    let Some(mut file) = files::open_read(path)? else {
        return Ok(None);
    };
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buf)
            .map_err(|err| FetchError::from_io(&err))?;
        if count == 0 {
            break;
        }
        out.extend_from_slice(&buf[..count]);
        if out.len() > limit {
            break;
        }
    }
    Ok(Some(out))
}

/// The hash of what the file holds, and how many bytes that were.
pub(crate) async fn hash_state(
    path: &Path,
    cancel: &CancellationToken,
) -> Result<(Sha256, u64), FetchError> {
    let Some(std) = files::open_read(path)? else {
        return Err(FetchError::Io);
    };
    let mut file = tokio::fs::File::from_std(std);
    let mut hasher = Sha256::new();
    let mut hashed = 0u64;
    let mut buf = vec![0u8; pins::CHUNK_BYTES];
    loop {
        let count = tokio::select! {
            _ = cancel.cancelled() => return Err(FetchError::Cancelled),
            result = file.read(&mut buf) => result.map_err(|err| FetchError::from_io(&err))?,
        };
        if count == 0 {
            break;
        }
        hasher.update(&buf[..count]);
        hashed = hashed.saturating_add(count as u64);
    }
    Ok((hasher, hashed))
}

pub(crate) async fn hash_file(
    path: &Path,
    cancel: &CancellationToken,
) -> Result<String, FetchError> {
    let (state, _) = hash_state(path, cancel).await?;
    Ok(hex(&state.finalize()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Unlinks a temporary file when its write failed or was dropped half way.
struct TempGuard<'a>(&'a Path);

impl Drop for TempGuard<'_> {
    fn drop(&mut self) {
        let _ = rustix::fs::unlink(self.0);
    }
}

fn create_temp(dir: &Path, prefix: &str) -> Result<(PathBuf, std::fs::File), FetchError> {
    for _ in 0..32 {
        let number = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let name = format!(".{prefix}.tmp-{}-{number}", std::process::id());
        let path = dir.join(name);
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        match rustix::fs::open(&path, flags, files::mode_private()) {
            Ok(fd) => {
                rustix::fs::fchmod(&fd, files::mode_private()).map_err(FetchError::from_errno)?;
                return Ok((path, std::fs::File::from(fd)));
            }
            Err(Errno::EXIST) => continue,
            Err(err) => return Err(FetchError::from_errno(err)),
        }
    }
    Err(FetchError::Io)
}

pub(crate) async fn write_atomic(
    dir: &Path,
    target: &Path,
    prefix: &str,
    bytes: &[u8],
    mode: Mode,
) -> Result<(), FetchError> {
    match files::inspect(target)? {
        files::Entry::Dir => return Err(FetchError::Blocked),
        files::Entry::File(_) | files::Entry::Missing => {}
    }
    let (temp, std) = create_temp(dir, prefix)?;
    // After the rename there is nothing left under this name.
    let _guard = TempGuard(&temp);
    async {
        let mut file = tokio::fs::File::from_std(std);
        for piece in bytes.chunks(pins::CHUNK_BYTES) {
            file.write_all(piece)
                .await
                .map_err(|err| FetchError::from_io(&err))?;
            file.flush()
                .await
                .map_err(|err| FetchError::from_io(&err))?;
        }
        rustix::fs::fchmod(&file, mode).map_err(FetchError::from_errno)?;
        file.sync_all()
            .await
            .map_err(|err| FetchError::from_io(&err))?;
        drop(file);
        files::rename_replace(&temp, target)
    }
    .await
}
