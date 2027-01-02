//! The project's ignore rules, matched the way Git on a Mac matches them.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};

use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use pasokon_core::{CoreError, ErrorCode};
use unicode_normalization::UnicodeNormalization;

use super::errors;
use crate::daemon::desktop::files::host_dir;

const MAX_RULE_BYTES: u64 = 1024 * 1024;

struct Folder {
    ignore: Gitignore,
    exclude: Gitignore,
}

/// The rules of one project, read once per folder.
pub(crate) struct Rules {
    top: PathBuf,
    folders: HashMap<PathBuf, Folder>,
    global: Gitignore,
}

fn nfc(text: &str) -> String {
    text.nfc().collect()
}

fn builder() -> GitignoreBuilder {
    let mut builder = GitignoreBuilder::new("");
    let _ = builder.case_insensitive(true);
    builder
}

/// Reads one rule file; a link, another type or a missing file has no rules, as in Git.
fn read_rules(folder: &Path, name: &str) -> Result<Gitignore, CoreError> {
    let (file, _, _) = match host_dir::open_file(folder, &[OsString::from(name)]) {
        Ok(opened) => opened,
        Err(error)
            if matches!(
                error.code,
                ErrorCode::PathNotAllowed | ErrorCode::InvalidInput
            ) =>
        {
            return Ok(Gitignore::empty());
        }
        Err(_) => return Err(errors::rules_unreadable()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_RULE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| errors::rules_unreadable())?;
    if bytes.len() as u64 > MAX_RULE_BYTES {
        return Err(errors::rules_unreadable());
    }
    let mut builder = builder();
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    for line in text.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Ok(line) = std::str::from_utf8(line) {
            // A rule Git cannot read either matches nothing.
            let _ = builder.add_line(None, &nfc(line));
        }
    }
    builder.build().map_err(|_| errors::rules_unreadable())
}

/// The folder that holds `info/exclude`, also for a worktree whose `.git` is a file.
fn git_folder(folder: &Path) -> Option<PathBuf> {
    let git = std::fs::canonicalize(folder.join(".git")).ok()?;
    if git.is_dir() {
        return Some(git);
    }
    let text = read_short(folder, ".git")?;
    let own = std::fs::canonicalize(folder.join(text.strip_prefix("gitdir:")?.trim())).ok()?;
    match read_short(&own, "commondir") {
        Some(common) => std::fs::canonicalize(own.join(common.trim())).ok(),
        None => Some(own),
    }
}

fn read_short(folder: &Path, name: &str) -> Option<String> {
    let (file, _, _) = host_dir::open_file(folder, &[OsString::from(name)]).ok()?;
    let mut text = String::new();
    file.take(64 * 1024).read_to_string(&mut text).ok()?;
    Some(text)
}

fn read_exclude(folder: &Path) -> Result<Gitignore, CoreError> {
    let Some(git) = git_folder(folder) else {
        return Ok(Gitignore::empty());
    };
    match std::fs::canonicalize(git.join("info/exclude")) {
        Ok(path) => match (
            path.parent(),
            path.file_name().and_then(|name| name.to_str()),
        ) {
            (Some(parent), Some(name)) => read_rules(parent, name),
            _ => Ok(Gitignore::empty()),
        },
        Err(_) => Ok(Gitignore::empty()),
    }
}

impl Rules {
    /// Rules for a canonical project root; folders above its repository do not count.
    pub(crate) fn new(root: &Path) -> Self {
        let top = root
            .ancestors()
            .find(|folder| std::fs::symlink_metadata(folder.join(".git")).is_ok())
            .unwrap_or(root)
            .to_path_buf();
        let (global, _) = builder().build_global();
        Self {
            top,
            folders: HashMap::new(),
            global,
        }
    }

    fn folder(&mut self, path: &Path) -> Result<&Folder, CoreError> {
        if !self.folders.contains_key(path) {
            let folder = Folder {
                ignore: read_rules(path, ".gitignore")?,
                exclude: read_exclude(path)?,
            };
            self.folders.insert(path.to_path_buf(), folder);
        }
        self.folders.get(path).ok_or_else(errors::rules_unreadable)
    }

    /// Whether Git would ignore this entry; its parent folders were asked before.
    pub(crate) fn ignored(&mut self, path: &Path, is_dir: bool) -> Result<bool, CoreError> {
        let mut rest = String::new();
        for folder in path.ancestors().skip(1) {
            let Some(name) = path
                .strip_prefix(folder)
                .ok()
                .and_then(|rest| rest.to_str())
            else {
                return Ok(true);
            };
            rest = nfc(name);
            let rules = self.folder(folder)?;
            for rules in [&rules.ignore, &rules.exclude] {
                match rules.matched(&rest, is_dir) {
                    Match::Ignore(_) => return Ok(true),
                    Match::Whitelist(_) => return Ok(false),
                    Match::None => {}
                }
            }
            if folder == self.top {
                break;
            }
        }
        Ok(self.global.matched(&rest, is_dir).is_ignore())
    }
}
