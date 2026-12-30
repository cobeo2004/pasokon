use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pasokon::backend::cua::CuaHome;
use pasokon_core::{CoreError, ErrorCode};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

fn temp_root(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "pasokon-home-{}-{}-{label}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn good_env(home: &Path) -> HashMap<String, OsString> {
    let mut env = HashMap::new();
    env.insert("CUA_HOME".to_string(), home.as_os_str().to_os_string());
    env.insert("DO_NOT_TRACK".to_string(), OsString::from("1"));
    env.insert("CUA_TELEMETRY".to_string(), OsString::from("0"));
    env
}

fn check(
    home: &Path,
    user_home: &Path,
    env: &HashMap<String, OsString>,
) -> Result<CuaHome, CoreError> {
    CuaHome::check(home, user_home, |name| env.get(name).cloned())
}

fn assert_refused(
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

#[test]
fn check_accepts_a_missing_home_that_does_not_exist_yet() {
    let root = temp_root("missing");
    let user_home = root.join("user");
    std::fs::create_dir_all(&user_home).unwrap();
    let home = root.join("not-yet-created");
    assert!(!home.exists());
    let env = good_env(&home);
    let checked = check(&home, &user_home, &env).unwrap();
    assert_eq!(checked.home(), home.as_path());
    assert_eq!(checked.tag(), cua_vmm::container::home_tag_for(&home));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_a_relative_home() {
    let root = temp_root("relative");
    let user_home = root.join("user");
    std::fs::create_dir_all(&user_home).unwrap();
    let home = Path::new("relative/home");
    let env = good_env(home);
    let error = assert_refused(home, &user_home, &env, "CUA_HOME");
    assert!(error.message.contains("absolute"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_cua_home_when_unset_or_different_without_echoing_the_value() {
    let root = temp_root("cua-home");
    let user_home = root.join("user");
    std::fs::create_dir_all(&user_home).unwrap();
    let home = root.join("cua");
    std::fs::create_dir_all(&home).unwrap();

    let mut env = good_env(&home);
    env.remove("CUA_HOME");
    assert_refused(&home, &user_home, &env, "CUA_HOME");

    let sentinel = "TOPSECRET_PATH_VALUE_123";
    env.insert("CUA_HOME".to_string(), OsString::from(sentinel));
    let error = assert_refused(&home, &user_home, &env, "CUA_HOME");
    assert!(!error.message.contains(sentinel));
    assert!(!error.message.contains(home.to_string_lossy().as_ref()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_wrong_or_missing_do_not_track_and_cua_telemetry() {
    let root = temp_root("env");
    let user_home = root.join("user");
    std::fs::create_dir_all(&user_home).unwrap();
    let home = root.join("cua");
    std::fs::create_dir_all(&home).unwrap();

    let mut env = good_env(&home);
    env.remove("DO_NOT_TRACK");
    assert_refused(&home, &user_home, &env, "DO_NOT_TRACK");
    env.insert(
        "DO_NOT_TRACK".to_string(),
        OsString::from("SECRET_TRACK_VALUE"),
    );
    assert_refused(&home, &user_home, &env, "DO_NOT_TRACK");

    let mut env = good_env(&home);
    env.remove("CUA_TELEMETRY");
    assert_refused(&home, &user_home, &env, "CUA_TELEMETRY");
    env.insert(
        "CUA_TELEMETRY".to_string(),
        OsString::from("SECRET_TELEMETRY_VALUE"),
    );
    assert_refused(&home, &user_home, &env, "CUA_TELEMETRY");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_cua_secure_default_when_set() {
    let root = temp_root("secure");
    let user_home = root.join("user");
    std::fs::create_dir_all(&user_home).unwrap();
    let home = root.join("cua");
    std::fs::create_dir_all(&home).unwrap();
    let mut env = good_env(&home);
    env.insert(
        "CUA_SECURE_DEFAULT".to_string(),
        OsString::from("SECRET_SECURE_VALUE"),
    );
    assert_refused(&home, &user_home, &env, "CUA_SECURE_DEFAULT");
    env.insert("CUA_SECURE_DEFAULT".to_string(), OsString::from(""));
    assert_refused(&home, &user_home, &env, "CUA_SECURE_DEFAULT");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_home_equal_to_or_inside_the_persons_cua_folder() {
    let root = temp_root("inside");
    let user_home = root.join("user");
    let user_cua = user_home.join(".cua");
    let nested = user_cua.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    for home in [&user_cua, &nested] {
        let env = good_env(home);
        assert_refused(home, &user_home, &env, "CUA_HOME");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_a_symlink_into_the_persons_cua_folder() {
    let root = temp_root("symlink");
    let user_home = root.join("user");
    let user_cua = user_home.join(".cua");
    std::fs::create_dir_all(&user_cua).unwrap();
    let link = root.join("link");
    std::os::unix::fs::symlink(&user_cua, &link).unwrap();
    let env = good_env(&link);
    assert_refused(&link, &user_home, &env, "CUA_HOME");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_a_dot_dot_path_into_the_persons_cua_folder() {
    let root = temp_root("dotdot");
    let user_home = root.join("user");
    let user_cua = user_home.join(".cua");
    let sub = user_cua.join("sub");
    let ok = user_home.join("ok");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(&ok).unwrap();
    let home = ok.join("..").join(".cua").join("sub");
    let env = good_env(&home);
    assert_refused(&home, &user_home, &env, "CUA_HOME");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_every_runtime_override_variable_when_set() {
    let root = temp_root("runtime");
    let user_home = root.join("user");
    std::fs::create_dir_all(&user_home).unwrap();
    let home = root.join("cua");
    std::fs::create_dir_all(&home).unwrap();
    for name in [
        "CUA_RUNTIME_CONTAINER",
        "CUA_RUNTIME_LINUX",
        "CUA_RUNTIME_CONTAINER_PATH",
        "CUA_RUNTIME_LINUX_PATH",
    ] {
        let mut env = good_env(&home);
        env.insert(name.to_string(), OsString::from("SECRET_RUNTIME_VALUE"));
        assert_refused(&home, &user_home, &env, name);
        env.insert(name.to_string(), OsString::from(""));
        assert_refused(&home, &user_home, &env, name);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_any_dot_dot_even_when_the_result_is_safe() {
    let root = temp_root("dotdot-safe");
    let user_home = root.join("user");
    let first = root.join("first");
    let second = root.join("second");
    std::fs::create_dir_all(&user_home).unwrap();
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let home = first.join("..").join("second");
    let env = good_env(&home);
    let error = assert_refused(&home, &user_home, &env, "CUA_HOME");
    assert!(error.message.contains(".."));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_a_dangling_symlink_at_any_level() {
    let root = temp_root("dangling");
    let user_home = root.join("user");
    let user_cua = user_home.join(".cua");
    std::fs::create_dir_all(&user_cua).unwrap();
    let link = root.join("dangling");
    std::os::unix::fs::symlink(user_cua.join("later"), &link).unwrap();
    let env = good_env(&link);
    assert_refused(&link, &user_home, &env, "CUA_HOME");

    let dir_link = root.join("missing-dir");
    std::os::unix::fs::symlink(root.join("no-target"), &dir_link).unwrap();
    let below = dir_link.join("child");
    let env = good_env(&below);
    assert_refused(&below, &user_home, &env, "CUA_HOME");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn refuses_the_local_cua_folder_and_anything_inside_it() {
    let root = temp_root("cua-local");
    let user_home = root.join("user");
    let local = user_home.join(".cua-local");
    let nested = local.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    for home in [&local, &nested] {
        let env = good_env(home);
        assert_refused(home, &user_home, &env, "CUA_HOME");
    }
    let _ = std::fs::remove_dir_all(&root);
}
