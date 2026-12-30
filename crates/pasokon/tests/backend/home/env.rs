use std::ffi::OsString;

use super::helpers::{assert_refused, good_env, temp_root};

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
