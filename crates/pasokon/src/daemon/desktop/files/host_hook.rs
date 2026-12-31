//! Test hooks at the host file seams.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

type Hook = Box<dyn FnOnce() + Send>;

fn hooks(kind: &str) -> &'static Mutex<HashMap<String, Hook>> {
    static READ: OnceLock<Mutex<HashMap<String, Hook>>> = OnceLock::new();
    static WRITE: OnceLock<Mutex<HashMap<String, Hook>>> = OnceLock::new();
    if kind == "write" {
        WRITE.get_or_init(|| Mutex::new(HashMap::new()))
    } else {
        READ.get_or_init(|| Mutex::new(HashMap::new()))
    }
}

fn set(kind: &str, path: &Path, hook: impl FnOnce() + Send + 'static) {
    let key = path.to_string_lossy().into_owned();
    let mut guard = match hooks(kind).lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.insert(key, Box::new(hook));
}

fn run(kind: &str, path: &Path) {
    let key = path.to_string_lossy().into_owned();
    let hook = {
        let mut guard = match hooks(kind).lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.remove(&key)
    };
    if let Some(hook) = hook {
        hook();
    }
}

/// Runs a hook once after a read path is resolved and before its walk.
pub(crate) fn on_read(path: &Path) {
    run("read", path);
}

/// Runs a hook once just before a write links its file into place.
pub(crate) fn on_write(path: &Path) {
    run("write", path);
}

/// Registers a read hook for the resolved path.
pub(crate) fn set_read(path: &str, hook: impl FnOnce() + Send + 'static) {
    set("read", Path::new(path), hook);
}

/// Registers a write hook for the canonical root joined with the parts.
pub(crate) fn set_write(path: &str, hook: impl FnOnce() + Send + 'static) {
    set("write", Path::new(path), hook);
}

fn no_link() -> &'static Mutex<HashSet<String>> {
    static NO_LINK: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    NO_LINK.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Makes the next `linkat` for this path answer `NOTSUP`.
pub(crate) fn set_link_notsup(path: &str) {
    let mut guard = match no_link().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.insert(path.to_string());
}

/// Takes whether `linkat` for this path must answer `NOTSUP`.
pub(crate) fn take_link_notsup(path: &Path) -> bool {
    let key = path.to_string_lossy();
    let mut guard = match no_link().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.remove(key.as_ref())
}
