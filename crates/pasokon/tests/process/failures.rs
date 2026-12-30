use std::os::unix::fs::symlink;
use std::process::Command;
use std::time::Duration;

use serde_json::json;

use super::http;
use super::support::{Daemon, VALID_LINE, dirs, read_json};

const READY_TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(15);

#[test]
fn no_first_line_is_an_error() {
    let dirs = dirs();
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.close_stdin();
    let line = daemon.read_line(READY_TIMEOUT);
    let value = read_json(&line);
    assert_eq!(value["ready"], false, "line: {line}");
    assert_eq!(value["error"]["code"], "invalid_input");
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);
    assert!(outcome.extra_stdout.is_empty());
    assert!(!dirs.data_dir.join("daemon.json").exists());
}

#[test]
fn broken_and_wrong_first_lines_are_errors() {
    let cases = [
        "{\"protocol\":1,",
        "{\"protocol\":2,\"settings\":{}}",
        "{\"protocol\":\"one\",\"settings\":{}}",
        "{\"protocol\":1,\"settings\":{\"unknown\":1}}",
        "{\"protocol\":1,\"settings\":{},\"extra\":true}",
        "{\"protocol\":1}",
        "{\"protocol\":1,\"settings\":{\"maxRunning\":0}}",
    ];
    for case in cases {
        let dirs = dirs();
        let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
        daemon.send_raw(case);
        daemon.send_raw("\n");
        let line = daemon.read_line(READY_TIMEOUT);
        let value = read_json(&line);
        assert_eq!(value["ready"], false, "case: {case}; line: {line}");
        assert_eq!(value["error"]["code"], "invalid_input", "case: {case}");
        let outcome = daemon.finish(EXIT_TIMEOUT);
        assert_eq!(outcome.code, Some(1), "case: {case}");
        assert!(outcome.extra_stdout.is_empty(), "case: {case}");
    }
}

#[test]
fn symlink_and_file_data_folders_are_refused() {
    let link_dirs = dirs();
    let real = link_dirs.temp.path().join("real");
    std::fs::create_dir_all(&real).expect("real dir");
    symlink(&real, &link_dirs.data_dir).expect("symlink");
    let mut daemon = Daemon::spawn(&link_dirs, &[], &link_dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let value = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(value["ready"], false, "symlink: {value:?}");
    assert_eq!(value["error"]["code"], "backend_failed");
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);

    let file_dirs = dirs();
    std::fs::create_dir_all(file_dirs.temp.path()).expect("temp");
    std::fs::write(&file_dirs.data_dir, b"not a folder").expect("file");
    let mut daemon = Daemon::spawn(&file_dirs, &[], &file_dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let value = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(value["ready"], false, "file: {value:?}");
    assert_eq!(value["error"]["code"], "backend_failed");
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);
}

#[test]
fn symlink_data_folders_with_slash_or_dot_are_refused() {
    for suffix in ["/", "/."] {
        let mut dirs = dirs();
        let real = dirs.temp.path().join("real");
        std::fs::create_dir_all(&real).expect("real dir");
        let link = dirs.data_dir.clone();
        symlink(&real, &link).expect("symlink");
        dirs.data_dir = format!("{}{suffix}", link.display()).into();
        let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
        daemon.send_line(VALID_LINE);
        let value = read_json(&daemon.read_line(READY_TIMEOUT));
        assert_eq!(value["ready"], false, "suffix {suffix}: {value:?}");
        assert_eq!(value["error"]["code"], "backend_failed", "suffix {suffix}");
        let outcome = daemon.finish(EXIT_TIMEOUT);
        assert_eq!(
            outcome.code,
            Some(1),
            "suffix {suffix}; stderr: {}",
            outcome.stderr
        );
    }
}

#[test]
fn a_data_folder_with_dotdot_is_refused() {
    let mut dirs = dirs();
    let sub = dirs.temp.path().join("sub");
    std::fs::create_dir_all(&sub).expect("sub dir");
    dirs.data_dir = sub.join("..").join("data");
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let value = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(value["ready"], false, "{value:?}");
    assert_eq!(value["error"]["code"], "backend_failed");
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);
}

#[test]
fn an_old_daemon_json_is_gone_after_a_start_that_fails_on_its_first_line() {
    let dirs = dirs();
    std::fs::create_dir_all(&dirs.data_dir).expect("data dir");
    let stale = dirs.data_dir.join("daemon.json");
    std::fs::write(&stale, br#"{"pid":999999,"token":"old"}"#).expect("stale daemon.json");
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.send_raw("{\"protocol\":1,");
    daemon.send_raw("\n");
    let value = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(value["ready"], false, "{value:?}");
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);
    assert!(!stale.exists(), "stale daemon.json must be removed");
}

#[test]
fn cua_api_key_with_the_marker_set_is_refused() {
    let dirs = dirs();
    let cua_home = dirs.data_dir.join("cua").to_string_lossy().into_owned();
    let extra = [
        ("PASOKON_DAEMON_ENV", "1"),
        ("CUA_HOME", cua_home.as_str()),
        ("CUA_TELEMETRY", "0"),
        ("DO_NOT_TRACK", "1"),
        ("CUA_API_KEY", "secret-api-key"),
    ];
    let mut daemon = Daemon::spawn(&dirs, &extra, &dirs.docker_host);
    daemon.close_stdin();
    let line = daemon.read_line(READY_TIMEOUT);
    let value = read_json(&line);
    assert_eq!(value["ready"], false, "line: {line}");
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);
}

#[test]
fn bad_daemon_usage_exits_two_with_one_usage_line() {
    for args in [
        vec!["daemon"],
        vec!["daemon", "--data-dir", "/tmp/somewhere"],
        vec!["daemon", "--stdio-parent", "--unknown"],
        vec!["daemon", "--stdio-parent", "--data-dir"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pasokon"))
            .args(&args)
            .output()
            .expect("run pasokon");
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(stderr.lines().count(), 1, "args: {args:?}: {stderr:?}");
        assert!(stderr.starts_with("usage: "), "args: {args:?}: {stderr:?}");
    }
}

#[test]
fn wrong_environment_with_marker_set_is_an_error_not_a_second_exec() {
    let dirs = dirs();
    let extra = [
        ("PASOKON_DAEMON_ENV", "1"),
        ("CUA_HOME", "/definitely/wrong/cua"),
    ];
    let mut daemon = Daemon::spawn(&dirs, &extra, &dirs.docker_host);
    daemon.close_stdin();
    let line = daemon.read_line(READY_TIMEOUT);
    let value = read_json(&line);
    assert_eq!(value["ready"], false, "line: {line}");
    assert_eq!(value["error"]["code"], "backend_failed");
    assert!(
        value["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("CUA_HOME")),
        "line: {line}"
    );
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);
    assert!(outcome.extra_stdout.is_empty());
}

#[test]
fn a_secret_word_in_a_broken_body_reaches_neither_the_answer_nor_stderr() {
    let dirs = dirs();
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let ready = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true);
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"]
        .as_str()
        .expect("operator")
        .to_string();
    let secret = "TOPSECRETWORD-IN-BODY";
    let body = format!("{{\"maxRunning\":\"{secret}\"");
    let response = http::sync_request(
        port,
        "PUT",
        "/v1/operator/settings",
        &http::headers(port, &operator),
        body.as_bytes(),
    );
    assert_eq!(response.status, 400, "body: {}", response.text());
    assert_eq!(
        response.json(),
        json!({
            "error": {
                "code": "invalid_input",
                "message": "The request is not valid."
            }
        })
    );
    assert!(!response.text().contains(secret));
    daemon.close_stdin();
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
    assert!(!outcome.stderr.contains(secret));
    assert!(!outcome.stderr.contains("maxRunning"));
    assert!(!outcome.stderr.contains(&operator));
}
