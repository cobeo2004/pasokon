use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pasokon::backend::cua::CuaHome;
use pasokon_core::{CoreError, ErrorCode};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

pub(super) fn temp_root(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "pasokon-home-{}-{}-{label}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

pub(super) fn good_env(home: &Path) -> HashMap<String, OsString> {
    let mut env = HashMap::new();
    env.insert("CUA_HOME".to_string(), home.as_os_str().to_os_string());
    env.insert("DO_NOT_TRACK".to_string(), OsString::from("1"));
    env.insert("CUA_TELEMETRY".to_string(), OsString::from("0"));
    env
}

pub(super) fn check(
    home: &Path,
    user_home: &Path,
    env: &HashMap<String, OsString>,
) -> Result<CuaHome, CoreError> {
    CuaHome::check(home, user_home, |name| env.get(name).cloned())
}

pub(super) fn assert_refused(
    home: &Path,
    user_home: &Path,
    env: &HashMap<String, OsString>,
    variable: &str,
) -> CoreError {
    let error = check(home, user_home, env).expect_err("check should refuse");
    assert_eq!(error.code, ErrorCode::BackendFailed, "{}", error.message);
    assert!(
        error.message.contains(variable),
        "message {:?} must name {variable}",
        error.message
    );
    for value in env.values() {
        if let Some(text) = value.to_str()
            && text.len() > 4
        {
            assert!(
                !error.message.contains(text),
                "message {:?} must not contain value {text:?}",
                error.message
            );
        }
    }
    error
}
