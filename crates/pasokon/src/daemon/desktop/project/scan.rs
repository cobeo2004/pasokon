//! Walking a workspace project and deciding which entries to copy.

use std::ffi::OsString;
use std::path::{Component, Path};
use std::sync::{Arc, Mutex, MutexGuard};

use ignore::WalkBuilder;
use pasokon_core::project::{Left, left_out};
use pasokon_core::{CoreError, ErrorCode};

use super::errors::{self, StepError};
use super::listing::path_parts;
use super::rules::Rules;
use crate::daemon::desktop::files::host_dir;

enum Choice {
    Keep,
    Hide,
    Secret,
}

fn choice(name: Option<&str>, is_dir: bool) -> Choice {
    match name {
        None => Choice::Hide,
        Some(name) => match left_out(name, is_dir) {
            None => Choice::Keep,
            Some(Left::Hidden) => Choice::Hide,
            Some(Left::Secret) => Choice::Secret,
        },
    }
}

/// The most files and links a walk will collect.
pub(crate) const MAX_FILES: usize = 200_000;
const MAX_SECRETS: usize = 50;

/// What a scan found for one entry.
pub(crate) enum Kind {
    /// A regular file.
    File,
    /// A symbolic link and its raw target.
    Link { target: OsString },
}

/// One entry kept by a scan, with a `/` relative path.
pub(crate) struct Entry {
    pub(crate) path: String,
    pub(crate) kind: Kind,
}

/// The scan result before file contents are read.
pub(crate) struct Scan {
    pub(crate) entries: Vec<Entry>,
    pub(crate) skipped_secrets: Vec<String>,
    pub(crate) more: bool,
    pub(crate) file_bytes: u64,
    pub(crate) file_count: u64,
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for part in rest.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_str()?.to_string()),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

struct Seen {
    rules: Rules,
    secrets: Vec<String>,
    failed: Option<CoreError>,
}

fn lock(seen: &Mutex<Seen>) -> MutexGuard<'_, Seen> {
    match seen.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn io_step(error: Option<&std::io::Error>) -> StepError {
    match error {
        Some(error) if error.kind() == std::io::ErrorKind::NotFound => StepError::Changed,
        _ => StepError::Failed(errors::local_io()),
    }
}

/// Walks the project, leaving out hidden, ignored and secret entries.
pub(crate) fn scan(root: &Path) -> Result<Scan, StepError> {
    if !root.is_dir() {
        return Err(StepError::Failed(errors::no_project_folder()));
    }
    let seen = Arc::new(Mutex::new(Seen {
        rules: Rules::new(root),
        secrets: Vec::new(),
        failed: None,
    }));
    let filter_root = root.to_path_buf();
    let filter_seen = Arc::clone(&seen);
    let mut builder = WalkBuilder::new(root);
    builder
        .standard_filters(false)
        .follow_links(false)
        .threads(1);
    builder.filter_entry(move |entry| {
        if entry.depth() == 0 {
            return true;
        }
        let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
        let choice = choice(entry.file_name().to_str(), is_dir);
        if matches!(choice, Choice::Hide) {
            return false;
        }
        let mut seen = lock(&filter_seen);
        if matches!(choice, Choice::Secret) {
            if let Some(path) = relative(&filter_root, entry.path()) {
                seen.secrets.push(path);
            }
            return false;
        }
        if seen.failed.is_some() {
            return false;
        }
        match seen.rules.ignored(entry.path(), is_dir) {
            Ok(false) => {}
            Ok(true) => return false,
            Err(error) => {
                seen.failed = Some(error);
                return false;
            }
        }
        true
    });
    let mut entries = Vec::new();
    let mut file_bytes = 0u64;
    let mut file_count = 0u64;
    let mut more = false;
    for result in builder.build() {
        let entry = result.map_err(|error| io_step(error.io_error()))?;
        if entry.depth() == 0 {
            continue;
        }
        let Some(kind) = entry.file_type() else {
            continue;
        };
        let is_file = kind.is_file();
        let is_link = kind.is_symlink();
        if !is_file && !is_link {
            continue;
        }
        if entries.len() >= MAX_FILES {
            more = true;
            break;
        }
        let Some(path) = relative(root, entry.path()) else {
            return Err(StepError::Failed(errors::local_io()));
        };
        if is_file {
            let size = std::fs::symlink_metadata(entry.path())
                .map_err(|error| io_step(Some(&error)))?
                .len();
            file_bytes = file_bytes.saturating_add(size);
            file_count = file_count.saturating_add(1);
            entries.push(Entry {
                path,
                kind: Kind::File,
            });
        } else {
            let target = match host_dir::read_link(root, &path_parts(&path)?) {
                Ok(target) => target,
                Err(error) if error.code == ErrorCode::PathNotAllowed => {
                    return Err(StepError::Changed);
                }
                Err(error) => return Err(StepError::Failed(error)),
            };
            entries.push(Entry {
                path,
                kind: Kind::Link { target },
            });
        }
    }
    entries.sort_by(|left, right| left.path.cmp(&right.path));
    let mut seen = lock(&seen);
    if let Some(error) = seen.failed.take() {
        return Err(StepError::Failed(error));
    }
    let mut skipped_secrets = std::mem::take(&mut seen.secrets);
    skipped_secrets.sort();
    skipped_secrets.truncate(MAX_SECRETS);
    Ok(Scan {
        entries,
        skipped_secrets,
        more,
        file_bytes,
        file_count,
    })
}

#[cfg(test)]
mod tests {
    use super::{Choice, choice};

    #[test]
    fn a_name_that_is_not_utf8_is_hidden_and_not_secret() {
        assert!(matches!(choice(None, false), Choice::Hide));
        assert!(matches!(choice(None, true), Choice::Hide));
    }
}
