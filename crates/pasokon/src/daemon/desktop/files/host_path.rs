//! Host paths restricted to the folder of a Space's workspace.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use cua_spacesd_client::check_host_relative_path;
use pasokon_core::{Limits, check_file_size};

use super::super::errors;

/// A resolved host file under its workspace folder.
#[derive(Clone)]
pub(crate) struct OutTarget {
    pub(crate) workspace: PathBuf,
    pub(crate) rel: String,
}

/// Resolves a workspace root and where a download file lands inside it.
pub(crate) async fn resolve_out(
    workspace: Option<String>,
    to: String,
) -> Result<OutTarget, pasokon_core::CoreError> {
    if to.ends_with('/') {
        return Err(errors::invalid_input());
    }
    tokio::task::spawn_blocking(move || resolve_out_blocking(workspace, &to))
        .await
        .map_err(|_| errors::desktop_failed())?
}

/// Reads a regular host file inside the workspace, at most the limit plus one byte.
pub(crate) async fn read_in(
    workspace: Option<String>,
    from: String,
    limits: Limits,
) -> Result<Vec<u8>, pasokon_core::CoreError> {
    tokio::task::spawn_blocking(move || read_in_blocking(workspace, &from, limits))
        .await
        .map_err(|_| errors::desktop_failed())?
}

fn resolve_out_blocking(
    workspace: Option<String>,
    to: &str,
) -> Result<OutTarget, pasokon_core::CoreError> {
    let root = workspace_root(workspace)?;
    if to.contains('\0') || has_parent(to) {
        return Err(errors::path_not_allowed());
    }
    let raw = Path::new(to);
    let candidate = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    let target = existing_target(&root, &candidate, raw.is_absolute())?;
    let rel = relative_inside(&root, &target)?;
    if rel.is_empty() {
        return Err(errors::invalid_input());
    }
    if !rel
        .split('/')
        .all(|part| !part.eq_ignore_ascii_case(".git"))
    {
        return Err(errors::path_not_allowed());
    }
    check_host_relative_path(&rel).map_err(|_| errors::path_not_allowed())?;
    Ok(OutTarget {
        workspace: root,
        rel,
    })
}

fn existing_target(
    root: &Path,
    candidate: &Path,
    _absolute: bool,
) -> Result<PathBuf, pasokon_core::CoreError> {
    match std::fs::canonicalize(candidate) {
        Ok(canonical) => {
            if !canonical.starts_with(root) {
                return Err(errors::path_not_allowed());
            }
            if canonical == root {
                return Err(errors::invalid_input());
            }
            match std::fs::metadata(&canonical) {
                Ok(meta) if meta.is_dir() => Err(errors::invalid_input()),
                Ok(_) => Err(errors::already_there()),
                Err(_) => Err(errors::path_not_allowed()),
            }
        }
        Err(_) => {
            if std::fs::symlink_metadata(candidate).is_ok() {
                return Err(errors::already_there());
            }
            missing_target(root, candidate)
        }
    }
}

fn missing_target(root: &Path, candidate: &Path) -> Result<PathBuf, pasokon_core::CoreError> {
    let mut ancestor = candidate.to_path_buf();
    loop {
        if std::fs::symlink_metadata(&ancestor).is_ok() {
            break;
        }
        if !ancestor.pop() {
            return Err(errors::path_not_allowed());
        }
    }
    let canonical = std::fs::canonicalize(&ancestor).map_err(|_| errors::path_not_allowed())?;
    if !canonical.starts_with(root) {
        return Err(errors::path_not_allowed());
    }
    let rest = candidate
        .strip_prefix(&ancestor)
        .map_err(|_| errors::path_not_allowed())?;
    let mut target = canonical;
    for part in rest.components() {
        match part {
            Component::Normal(name) => target.push(name),
            _ => return Err(errors::path_not_allowed()),
        }
    }
    if !target.starts_with(root) {
        return Err(errors::path_not_allowed());
    }
    Ok(target)
}

fn relative_inside(root: &Path, target: &Path) -> Result<String, pasokon_core::CoreError> {
    let rest = target
        .strip_prefix(root)
        .map_err(|_| errors::path_not_allowed())?;
    let mut parts = Vec::new();
    for part in rest.components() {
        match part {
            Component::Normal(name) => match name.to_str() {
                Some(text) => parts.push(text.to_string()),
                None => return Err(errors::path_not_allowed()),
            },
            _ => return Err(errors::path_not_allowed()),
        }
    }
    Ok(parts.join("/"))
}

fn read_in_blocking(
    workspace: Option<String>,
    from: &str,
    limits: Limits,
) -> Result<Vec<u8>, pasokon_core::CoreError> {
    let root = workspace_root(workspace)?;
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
    if !resolved.starts_with(&root) {
        return Err(errors::path_not_allowed());
    }
    let checked = std::fs::metadata(&resolved).map_err(|_| errors::path_not_allowed())?;
    if !checked.file_type().is_file() {
        return Err(errors::path_not_allowed());
    }
    check_file_size(checked.len(), &limits)?;
    #[cfg(feature = "testing")]
    run_test_hook(&resolved);
    let file = std::fs::File::open(&resolved).map_err(|_| errors::path_not_allowed())?;
    let opened = file.metadata().map_err(|_| errors::path_not_allowed())?;
    if !opened.file_type().is_file() || !same_file(&checked, &opened) {
        return Err(errors::path_not_allowed());
    }
    let cap = limits.max_file_bytes.saturating_add(1);
    let mut bytes = Vec::new();
    file.take(cap)
        .read_to_end(&mut bytes)
        .map_err(|_| errors::path_not_allowed())?;
    check_file_size(bytes.len() as u64, &limits)?;
    Ok(bytes)
}

fn same_file(left: &std::fs::Metadata, right: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn workspace_root(workspace: Option<String>) -> Result<PathBuf, pasokon_core::CoreError> {
    let path = workspace.ok_or_else(errors::path_not_allowed)?;
    std::fs::canonicalize(path).map_err(|_| errors::path_not_allowed())
}

fn has_parent(path: &str) -> bool {
    Path::new(path)
        .components()
        .any(|part| matches!(part, Component::ParentDir))
}

#[cfg(feature = "testing")]
type HostHook = Box<dyn FnOnce() + Send>;

#[cfg(feature = "testing")]
fn hooks() -> &'static std::sync::Mutex<std::collections::HashMap<String, HostHook>> {
    static HOOKS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, HostHook>>,
    > = std::sync::OnceLock::new();
    HOOKS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[cfg(feature = "testing")]
pub(crate) fn set_test_hook(path: &str, hook: impl FnOnce() + Send + 'static) {
    let mut guard = match hooks().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.insert(path.to_string(), Box::new(hook));
}

#[cfg(feature = "testing")]
fn run_test_hook(path: &Path) {
    let key = path.to_string_lossy().into_owned();
    let hook = {
        let mut guard = match hooks().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.remove(&key)
    };
    if let Some(hook) = hook {
        hook();
    }
}
