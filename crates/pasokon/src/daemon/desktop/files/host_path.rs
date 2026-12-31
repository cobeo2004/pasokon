//! Host path names restricted to the folder of a Space's workspace.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use cua_spacesd_client::check_host_relative_path;
use pasokon_core::CoreError;

use super::super::errors;

/// Resolves the workspace folder to its canonical path.
pub(crate) fn workspace_root(workspace: Option<String>) -> Result<PathBuf, CoreError> {
    let path = workspace.ok_or_else(errors::path_not_allowed)?;
    std::fs::canonicalize(path).map_err(|_| errors::path_not_allowed())
}

/// Resolves a file to read from inside the workspace and returns its parts below the root.
pub(crate) fn inside_for_read(root: &Path, from: &str) -> Result<Vec<OsString>, CoreError> {
    if from.contains('\0') || has_parent(from) {
        return Err(errors::path_not_allowed());
    }
    let raw = Path::new(from);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    let resolved = std::fs::canonicalize(&joined).map_err(|_| errors::path_not_allowed())?;
    if !resolved.starts_with(root) {
        return Err(errors::path_not_allowed());
    }
    let rest = resolved
        .strip_prefix(root)
        .map_err(|_| errors::path_not_allowed())?;
    let mut parts = Vec::new();
    for part in rest.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_os_string()),
            _ => return Err(errors::path_not_allowed()),
        }
    }
    if parts.is_empty() {
        return Err(errors::path_not_allowed());
    }
    Ok(parts)
}

/// Checks a target on this Mac by name only and returns its parts below the root.
pub(crate) fn inside_for_write(root: &Path, to: &str) -> Result<Vec<OsString>, CoreError> {
    if to.contains('\0') || has_parent(to) {
        return Err(errors::path_not_allowed());
    }
    let raw = Path::new(to);
    let rest = if raw.is_absolute() {
        raw.strip_prefix(root)
            .ok()
            .or_else(|| below_root(root, raw))
            .ok_or_else(errors::path_not_allowed)?
    } else {
        raw
    };
    let mut parts = Vec::new();
    for part in rest.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_os_string()),
            Component::CurDir => {}
            _ => return Err(errors::path_not_allowed()),
        }
    }
    if parts.is_empty() {
        return Err(errors::invalid_input());
    }
    let mut names = Vec::with_capacity(parts.len());
    for part in &parts {
        let name = part.to_str().ok_or_else(errors::path_not_allowed)?;
        if seen_by_hfs(name).eq_ignore_ascii_case(".git") {
            return Err(errors::path_not_allowed());
        }
        names.push(name);
    }
    check_host_relative_path(&names.join("/")).map_err(|_| errors::path_not_allowed())?;
    Ok(parts)
}

/// The names below the folder on `path` that is the workspace itself, however it is spelled.
fn below_root<'a>(root: &Path, path: &'a Path) -> Option<&'a Path> {
    path.ancestors()
        .find(|folder| std::fs::canonicalize(folder).is_ok_and(|real| real == root))
        .and_then(|folder| path.strip_prefix(folder).ok())
}

/// The name without the characters HFS+ skips when it compares names.
fn seen_by_hfs(name: &str) -> String {
    name.chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{200c}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{206a}'..='\u{206f}'
                    | '\u{feff}'
            )
        })
        .collect()
}

fn has_parent(path: &str) -> bool {
    Path::new(path)
        .components()
        .any(|part| matches!(part, Component::ParentDir))
}
