//! The free-space check before the first image byte.

use std::path::Path;

use super::error::FetchError;
use super::pins::{self, Source};

pub(crate) fn check(source: &Source, home: &Path, missing: u64) -> Result<(), FetchError> {
    let free = match source.free_bytes {
        Some(bytes) => bytes,
        None => available(home)?,
    };
    let needed = missing
        .saturating_add(pins::UNPACK_BYTES)
        .saturating_add(pins::KEEP_FREE_BYTES);
    if free < needed {
        Err(FetchError::NoRoom { needed, free })
    } else {
        Ok(())
    }
}

fn available(home: &Path) -> Result<u64, FetchError> {
    let stats = rustix::fs::statvfs(home).map_err(FetchError::from_errno)?;
    let block = if stats.f_frsize == 0 {
        stats.f_bsize
    } else {
        stats.f_frsize
    };
    Ok((stats.f_bavail as u64).saturating_mul(block))
}
