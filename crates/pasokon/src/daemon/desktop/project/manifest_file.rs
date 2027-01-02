//! Reading `.pasokon.json` from the top of the workspace without following links.

use std::ffi::OsString;
use std::io::Read;
use std::path::Path;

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
    pub(crate) fn core_error(&self) -> CoreError {
        match self {
            Self::Unreadable => errors::manifest_unreadable(),
            Self::Invalid(details) => errors::manifest_invalid_list(details),
        }
    }
}

pub(crate) async fn read(root: &Path) -> Result<Option<Manifest>, CoreError> {
    read_detailed(root)
        .await
        .map_err(|problem| problem.core_error())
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
