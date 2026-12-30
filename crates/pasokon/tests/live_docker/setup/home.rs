use std::path::{Path, PathBuf};
use std::sync::Arc;

use cua_sdk::{Cua, CuaConfig};
use pasokon::backend::cua::CuaHome;

pub fn open_cua(home: &CuaHome) -> Arc<Cua> {
    let path = home.home();
    let config = CuaConfig {
        state_dir: Some(path.join("sandboxes").to_string_lossy().into_owned()),
        spaces_home: Some(path.to_string_lossy().into_owned()),
        ..Default::default()
    };
    Cua::embedded(config).expect("open embedded Cua")
}

pub(super) fn live_home() -> CuaHome {
    let raw = std::env::var_os("CUA_HOME").expect(
        "CUA_HOME must be set for live Docker tests; run with H=$(mktemp -d) CUA_HOME=$H ...",
    );
    let user_home = std::env::var_os("HOME").expect("HOME must be set for live Docker tests");
    let home_path = PathBuf::from(raw);
    let checked = CuaHome::check(&home_path, Path::new(&user_home), |name| {
        std::env::var_os(name)
    })
    .unwrap_or_else(|error| {
        panic!(
            "CUA_HOME was refused for live Docker tests: {}",
            error.message
        )
    });
    let resolved_home = std::fs::canonicalize(checked.home())
        .unwrap_or_else(|e| panic!("cannot resolve CUA_HOME: {e}"));
    let temp = std::env::temp_dir();
    let resolved_temp = std::fs::canonicalize(&temp).unwrap_or(temp);
    if resolved_home == resolved_temp || !resolved_home.starts_with(&resolved_temp) {
        panic!(
            "CUA_HOME must be under the temp folder {}; refusing {}",
            resolved_temp.display(),
            resolved_home.display()
        );
    }
    ensure_empty_or_marked(checked.home());
    checked
}

const MARKER: &str = ".pasokon-live-test";

fn ensure_empty_or_marked(home: &Path) {
    let entries: Vec<PathBuf> = match std::fs::read_dir(home) {
        Ok(entries) => entries.flatten().map(|entry| entry.path()).collect(),
        Err(_) => panic!("CUA_HOME must be an empty folder or hold only {MARKER}"),
    };
    if entries.is_empty() {
        std::fs::write(home.join(MARKER), b"pasokon live Docker tests\n")
            .unwrap_or_else(|error| panic!("cannot write {MARKER} in CUA_HOME: {error}"));
        return;
    }
    let marker = home.join(MARKER);
    if std::fs::symlink_metadata(&marker).is_ok_and(|meta| meta.file_type().is_file()) {
        return;
    }
    panic!("CUA_HOME must be empty or hold our {MARKER} marker; refusing to use it");
}
