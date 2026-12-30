use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub(super) type Snapshot = BTreeMap<PathBuf, (u64, Option<SystemTime>)>;

fn snapshot_dir(root: &Path, dir: &Path, out: &mut Snapshot) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        out.insert(relative, (meta.len(), meta.modified().ok()));
        if meta.is_dir() {
            snapshot_dir(root, &path, out);
        }
    }
}

pub(super) fn user_cua_snapshot() -> Snapshot {
    let mut out = Snapshot::new();
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return out;
    };
    let root = home.join(".cua");
    if root.exists() {
        snapshot_dir(&root, &root, &mut out);
    }
    out
}
