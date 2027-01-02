//! Hashing the files and checking the links of a scanned project.

use std::ffi::OsString;
use std::io::Read;
use std::path::Path;

use pasokon_core::{CoreError, ErrorCode, Limits, check_project_size};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::errors::{self, StepError};
use super::scan::{Kind, Scan};
use crate::daemon::desktop::files::host_dir;

const BLOCK: usize = 64 * 1024;

/// One project file in the list sent to the computer.
#[derive(Clone, Serialize)]
pub(crate) struct ListedFile {
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
    pub(crate) exec: bool,
}

/// One kept symbolic link in the list sent to the computer.
#[derive(Clone, Serialize)]
pub(crate) struct ListedLink {
    pub(crate) path: String,
    pub(crate) target: String,
}

/// The full listing of a project as it will be copied.
pub(crate) struct Listing {
    pub(crate) files: Vec<ListedFile>,
    pub(crate) links: Vec<ListedLink>,
    pub(crate) skipped_secrets: Vec<String>,
    pub(crate) skipped_links: u64,
    pub(crate) bytes: u64,
}

/// The list file uploaded into the computer's stage folder.
#[derive(Serialize)]
pub(crate) struct ListJson<'a> {
    pub(crate) source: &'a str,
    pub(crate) files: &'a [ListedFile],
    pub(crate) links: &'a [ListedLink],
}

/// Writes the compact JSON of a listing.
pub(crate) fn list_json(source: &str, listing: &Listing) -> Result<Vec<u8>, CoreError> {
    serde_json::to_vec(&ListJson {
        source,
        files: &listing.files,
        links: &listing.links,
    })
    .map_err(|_| errors::desktop_failed())
}

/// Lowercase hex of a SHA-256 digest.
pub(crate) fn hex_digest(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[usize::from(byte >> 4)] as char);
        text.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    text
}

/// Lowercase hex of the SHA-256 of some bytes.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex_digest(&Sha256::digest(bytes))
}

/// Splits a `/` relative path into checked OS path parts.
pub(crate) fn path_parts(path: &str) -> Result<Vec<OsString>, CoreError> {
    if path.is_empty() || path.starts_with('/') || path.contains('\0') {
        return Err(errors::local_io());
    }
    let mut parts = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(errors::local_io());
        }
        parts.push(OsString::from(part));
    }
    Ok(parts)
}

/// Keeps a relative link target only when it stays inside the project.
fn kept_target(link_path: &str, raw: &OsString) -> Option<String> {
    let text = raw.to_str()?;
    if text.is_empty() || text.contains('\0') || text.starts_with('/') {
        return None;
    }
    let mut stack: Vec<&str> = link_path.split('/').collect();
    stack.pop();
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            name => stack.push(name),
        }
    }
    Some(text.to_string())
}

/// Hashes every scanned file and keeps the links that point inside the project.
pub(crate) fn build(root: &Path, scan: Scan, limits: &Limits) -> Result<Listing, StepError> {
    let total_files = scan.file_count;
    let mut running = 0u64;
    let mut files = Vec::new();
    let mut links = Vec::new();
    let mut skipped_links = 0u64;
    let mut buf = [0u8; BLOCK];
    for entry in scan.entries {
        match entry.kind {
            Kind::File => {
                let parts = path_parts(&entry.path).map_err(StepError::Failed)?;
                #[cfg(feature = "testing")]
                crate::daemon::desktop::files::run_host_read_hook(&root.join(&entry.path));
                let opened = host_dir::open_file(root, &parts);
                let (mut file, size, exec) = match opened {
                    Ok(value) => value,
                    Err(error)
                        if matches!(
                            error.code,
                            ErrorCode::PathNotAllowed | ErrorCode::InvalidInput
                        ) =>
                    {
                        return Err(StepError::Changed);
                    }
                    Err(error) => return Err(StepError::Failed(error)),
                };
                let mut hasher = Sha256::new();
                let mut read_total = 0u64;
                loop {
                    let count = file
                        .read(&mut buf)
                        .map_err(|_| StepError::Failed(errors::local_io()))?;
                    if count == 0 {
                        break;
                    }
                    read_total = read_total.saturating_add(count as u64);
                    running = running.saturating_add(count as u64);
                    check_project_size(total_files, running, false, limits)
                        .map_err(StepError::Failed)?;
                    hasher.update(&buf[..count]);
                }
                if read_total != size {
                    return Err(StepError::Changed);
                }
                files.push(ListedFile {
                    path: entry.path,
                    size,
                    sha256: hex_digest(&hasher.finalize()),
                    exec,
                });
            }
            Kind::Link { target } => match kept_target(&entry.path, &target) {
                Some(target) => links.push(ListedLink {
                    path: entry.path,
                    target,
                }),
                None => skipped_links = skipped_links.saturating_add(1),
            },
        }
    }
    Ok(Listing {
        files,
        links,
        skipped_secrets: scan.skipped_secrets,
        skipped_links,
        bytes: running,
    })
}
