use std::fs::OpenOptions;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use pasokon::client::{ClientError, read_info_in};
use serde_json::json;
use tempfile::TempDir;

use super::daemon_file::{write_info, write_mode};

const NOT_RUNNING: &str =
    "The pasokon service is not running. Open Orca with the pasokon plugin on.";
const UNREADABLE: &str = "The service information could not be read.";
const MISMATCH: &str =
    "The pasokon command and the running service do not match. Update pasokon, then restart Orca.";

fn check(error: ClientError, code: &str, message: &str) {
    assert_eq!(error.code, code);
    assert_eq!(error.message, message);
}

fn dead_pid() -> u32 {
    let mut child = Command::new("/usr/bin/true").spawn().expect("spawn true");
    let pid = child.id();
    child.wait().expect("wait true");
    pid
}

#[test]
fn reads_a_valid_file_without_leaking_the_token_in_debug() {
    let temp = TempDir::new().expect("temp dir");
    let token = "token-secret-value";
    write_info(temp.path(), 4444, std::process::id(), token);
    let info = read_info_in(temp.path()).expect("read info");
    assert_eq!(info.port, 4444);
    assert_eq!(info.pid, std::process::id());
    assert_eq!(info.version, "0.1.0");
    assert_eq!(info.token, token);
    let debug = format!("{info:?}");
    assert!(!debug.contains(token), "{debug}");
}

#[test]
fn a_missing_file_is_daemon_not_running() {
    let temp = TempDir::new().expect("temp dir");
    let error = read_info_in(&temp.path().join("missing")).expect_err("missing");
    check(error, "daemon_not_running", NOT_RUNNING);
}

#[test]
fn a_link_rights_and_bad_shapes_are_unreadable() {
    let temp = TempDir::new().expect("temp dir");
    let dir = temp.path().join("data");
    let target = temp.path().join("elsewhere.json");
    write_info(temp.path(), 1, std::process::id(), "tok");
    std::fs::rename(temp.path().join("daemon.json"), &target).expect("move");
    std::fs::create_dir_all(&dir).expect("mkdir");
    symlink(&target, dir.join("daemon.json")).expect("symlink");
    check(
        read_info_in(&dir).expect_err("link"),
        "backend_failed",
        UNREADABLE,
    );

    for mode in [0o644, 0o640, 0o604, 0o601, 0o610] {
        let temp = TempDir::new().expect("temp dir");
        let text = json!({
            "port": 1,
            "pid": std::process::id(),
            "version": "0.1.0",
            "protocol": 1,
            "token": "tok"
        })
        .to_string();
        write_mode(&temp.path().join("daemon.json"), text.as_bytes(), mode);
        check(
            read_info_in(temp.path()).expect_err("rights"),
            "backend_failed",
            UNREADABLE,
        );
    }

    let shapes: Vec<Vec<u8>> = vec![
        b"not json".to_vec(),
        b"[]".to_vec(),
        b"{}".to_vec(),
        json!({"protocol": 1}).to_string().into_bytes(),
        json!({"protocol": 1, "port": "x", "pid": 1, "version": "v", "token": "t"})
            .to_string()
            .into_bytes(),
        json!({"protocol": 1, "port": 1, "pid": -1, "version": "v", "token": "t"})
            .to_string()
            .into_bytes(),
        vec![b' '; 16 * 1024 + 1],
    ];
    for bytes in shapes {
        let temp = TempDir::new().expect("temp dir");
        write_mode(&temp.path().join("daemon.json"), &bytes, 0o600);
        check(
            read_info_in(temp.path()).expect_err("shape"),
            "backend_failed",
            UNREADABLE,
        );
    }

    let temp = TempDir::new().expect("temp dir");
    std::fs::create_dir(temp.path().join("daemon.json")).expect("dir named daemon.json");
    check(
        read_info_in(temp.path()).expect_err("dir"),
        "backend_failed",
        UNREADABLE,
    );
}

#[test]
fn protocol_mismatch_comes_before_the_other_fields() {
    let temp = TempDir::new().expect("temp dir");
    let text = json!({
        "protocol": 2,
        "newShape": true,
        "port": "not a number"
    })
    .to_string();
    write_mode(&temp.path().join("daemon.json"), text.as_bytes(), 0o600);
    check(
        read_info_in(temp.path()).expect_err("newer"),
        "version_mismatch",
        MISMATCH,
    );

    let temp = TempDir::new().expect("temp dir");
    let text = json!({"protocol": 0}).to_string();
    write_mode(&temp.path().join("daemon.json"), text.as_bytes(), 0o600);
    check(
        read_info_in(temp.path()).expect_err("older"),
        "version_mismatch",
        MISMATCH,
    );
}

#[test]
fn unknown_fields_are_ignored() {
    let temp = TempDir::new().expect("temp dir");
    let text = json!({
        "port": 2323,
        "pid": std::process::id(),
        "version": "9.9.9",
        "protocol": 1,
        "token": "tok",
        "extra": {"nested": [1, 2, 3]}
    })
    .to_string();
    write_mode(&temp.path().join("daemon.json"), text.as_bytes(), 0o600);
    let info = read_info_in(temp.path()).expect("read");
    assert_eq!(info.port, 2323);
    assert_eq!(info.token, "tok");
}

#[test]
fn a_dead_pid_is_not_running_and_its_port_sees_no_connection() {
    let temp = TempDir::new().expect("temp dir");
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let port = listener.local_addr().expect("addr").port();
    let pid = dead_pid();
    write_info(temp.path(), port, pid, "tok");
    check(
        read_info_in(temp.path()).expect_err("dead pid"),
        "daemon_not_running",
        NOT_RUNNING,
    );
    assert!(
        listener.accept().is_err(),
        "the dead daemon's port must not be contacted"
    );
}

#[test]
fn a_pipe_named_daemon_json_is_refused_without_blocking() {
    let temp = TempDir::new().expect("temp dir");
    let path = temp.path().join("daemon.json");
    let status = Command::new("/usr/bin/mkfifo")
        .arg(&path)
        .status()
        .expect("run mkfifo");
    assert!(status.success(), "mkfifo failed");
    let permissions = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(&path, permissions).expect("fifo mode");
    let dir = temp.path().to_path_buf();
    let (sender, receiver) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let result = read_info_in(&dir);
        let _ = sender.send(result);
    });
    match receiver.recv_timeout(Duration::from_secs(2)) {
        Ok(result) => {
            check(
                result.expect_err("a pipe is not a regular file"),
                "backend_failed",
                UNREADABLE,
            );
            handle.join().expect("join reader");
        }
        Err(_) => {
            let _ = OpenOptions::new().write(true).open(&path);
            let _ = handle.join();
            panic!("a pipe named daemon.json blocked the open");
        }
    }
}
