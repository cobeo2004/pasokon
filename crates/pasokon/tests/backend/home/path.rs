use std::path::Path;

use super::helpers::{assert_refused, check, good_env, temp_root};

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
