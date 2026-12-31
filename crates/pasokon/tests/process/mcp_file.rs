use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::Duration;

use serde_json::json;

use super::http;
use super::support::{Daemon, Dirs, VALID_LINE, dirs, read_json};

const READY_TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(15);

fn mode(path: &Path) -> u32 {
    let metadata = std::fs::metadata(path).expect("metadata");
    metadata.permissions().mode() & 0o777
}

fn mcp_path(dirs: &Dirs) -> std::path::PathBuf {
    dirs.data_dir.join("mcp.json")
}

fn mcp_mode(dirs: &Dirs) -> String {
    let text = std::fs::read_to_string(mcp_path(dirs)).expect("mcp.json");
    let value = read_json(&text);
    value["mode"].as_str().expect("mode word").to_string()
}

fn settings_line(settings: &str) -> String {
    format!("{{\"protocol\":1,\"settings\":{settings}}}")
}

fn put_settings(port: u16, operator: &str, body: &str) -> http::Response {
    http::sync_request(
        port,
        "PUT",
        "/v1/operator/settings",
        &http::headers(port, operator),
        body.as_bytes(),
    )
}

fn max_running(port: u16, operator: &str) -> serde_json::Value {
    let response = http::sync_request(
        port,
        "GET",
        "/v1/operator/snapshot",
        &http::headers(port, operator),
        b"",
    );
    assert_eq!(response.status, 200, "{}", response.text());
    response.json()["snapshot"]["maxRunning"].clone()
}

#[test]
fn mcp_file_is_written_at_start_with_0600_and_kept_after_stop() {
    let dirs = dirs();
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let ready = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true, "{ready}");
    let path = mcp_path(&dirs);
    assert_eq!(mode(&path), 0o600);
    assert_eq!(
        std::fs::read_to_string(&path).expect("mcp.json"),
        r#"{"mode":"codemode"}"#
    );

    daemon.close_stdin();
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
    assert_eq!(mode(&path), 0o600);
    assert_eq!(
        std::fs::read_to_string(&path).expect("mcp.json"),
        r#"{"mode":"codemode"}"#
    );
}

#[test]
fn first_line_takes_each_field_alone_and_both_and_refuses_other_mode_words() {
    let cases = [
        (r#"{"mcpMode":"direct"}"#, "direct", 3),
        (r#"{"maxRunning":4}"#, "codemode", 4),
        (r#"{"maxRunning":4,"mcpMode":"direct"}"#, "direct", 4),
    ];
    for (settings, expected_mode, expected_running) in cases {
        let dirs = dirs();
        let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
        daemon.send_line(&settings_line(settings));
        let ready = read_json(&daemon.read_line(READY_TIMEOUT));
        assert_eq!(ready["ready"], true, "settings {settings}: {ready}");
        let port = ready["port"].as_u64().expect("port") as u16;
        let operator = ready["operatorToken"].as_str().expect("operator");
        assert_eq!(mcp_mode(&dirs), expected_mode, "settings {settings}");
        assert_eq!(mode(&mcp_path(&dirs)), 0o600, "settings {settings}");
        assert_eq!(max_running(port, operator), json!(expected_running));
        daemon.close_stdin();
        let outcome = daemon.finish(EXIT_TIMEOUT);
        assert_eq!(
            outcome.code,
            Some(0),
            "settings {settings}; stderr: {}",
            outcome.stderr
        );
    }

    for word in ["both", "Direct", "code", ""] {
        let dirs = dirs();
        let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
        daemon.send_line(&settings_line(&format!("{{\"mcpMode\":\"{word}\"}}")));
        let line = daemon.read_line(READY_TIMEOUT);
        let ready = read_json(&line);
        assert_eq!(ready["ready"], false, "word {word:?}: {line}");
        assert_eq!(ready["error"]["code"], "invalid_input", "word {word:?}");
        assert_eq!(
            ready["error"]["message"], "mcp_mode must be codemode or direct.",
            "word {word:?}"
        );
        let outcome = daemon.finish(EXIT_TIMEOUT);
        assert_eq!(outcome.code, Some(1), "word {word:?}");
        assert!(!mcp_path(&dirs).exists(), "word {word:?}");
    }
}

#[test]
fn put_settings_takes_each_field_alone_and_both_and_resets_left_out_mode() {
    let dirs = dirs();
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let ready = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true, "{ready}");
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"]
        .as_str()
        .expect("operator")
        .to_string();

    let response = put_settings(port, &operator, r#"{"mcpMode":"direct"}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(response.json(), json!({}));
    assert_eq!(mcp_mode(&dirs), "direct");
    assert_eq!(max_running(port, &operator), json!(3));

    let response = put_settings(port, &operator, r#"{"maxRunning":4}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(mcp_mode(&dirs), "codemode");
    assert_eq!(max_running(port, &operator), json!(4));

    let response = put_settings(port, &operator, r#"{"maxRunning":5,"mcpMode":"direct"}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(mcp_mode(&dirs), "direct");
    assert_eq!(max_running(port, &operator), json!(5));

    let response = put_settings(port, &operator, r#"{"idleSuspendMinutes":45}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(mcp_mode(&dirs), "codemode");
    assert_eq!(max_running(port, &operator), json!(3));

    let response = put_settings(port, &operator, r#"{"maxRunning":6,"mcpMode":"direct"}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    let response = put_settings(port, &operator, r#"{"maxRunning":7,"mcpMode":"wrong"}"#);
    assert_eq!(response.status, 400, "{}", response.text());
    assert_eq!(
        response.json(),
        json!({"error": {"code": "invalid_input", "message": "mcp_mode must be codemode or direct."}})
    );
    assert_eq!(mcp_mode(&dirs), "direct");
    assert_eq!(max_running(port, &operator), json!(6));

    daemon.close_stdin();
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
}

#[test]
fn put_settings_changes_the_file_only_when_the_mode_changed() {
    let dirs = dirs();
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let ready = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true, "{ready}");
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"]
        .as_str()
        .expect("operator")
        .to_string();
    let path = mcp_path(&dirs);
    let first_inode = std::fs::metadata(&path).expect("metadata").ino();
    let response = put_settings(port, &operator, r#"{"mcpMode":"codemode"}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(
        std::fs::metadata(&path).expect("metadata").ino(),
        first_inode
    );
    let response = put_settings(port, &operator, r#"{"maxRunning":4}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(
        std::fs::metadata(&path).expect("metadata").ino(),
        first_inode
    );
    assert_eq!(mcp_mode(&dirs), "codemode");

    let response = put_settings(port, &operator, r#"{"mcpMode":"direct"}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    let direct_inode = std::fs::metadata(&path).expect("metadata").ino();
    assert_ne!(direct_inode, first_inode);
    assert_eq!(mcp_mode(&dirs), "direct");
    assert_eq!(mode(&path), 0o600);
    let response = put_settings(
        port,
        &operator,
        r#"{"mcpMode":"direct","idleSuspendMinutes":45}"#,
    );
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(
        std::fs::metadata(&path).expect("metadata").ino(),
        direct_inode
    );
    assert_eq!(mcp_mode(&dirs), "direct");

    let response = put_settings(port, &operator, r#"{}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    let reset_inode = std::fs::metadata(&path).expect("metadata").ino();
    assert_ne!(reset_inode, direct_inode);
    assert_eq!(mcp_mode(&dirs), "codemode");
    assert_eq!(mode(&path), 0o600);
    let leftovers: Vec<String> = std::fs::read_dir(&dirs.data_dir)
        .expect("read data dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".mcp.tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    daemon.close_stdin();
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
}

#[test]
fn a_failed_mcp_file_write_is_logged_and_does_not_stop_start_or_fail_put() {
    let start_dirs = dirs();
    std::fs::create_dir_all(&start_dirs.data_dir).expect("data dir");
    std::fs::create_dir(mcp_path(&start_dirs)).expect("mcp.json directory");
    let mut daemon = Daemon::spawn(&start_dirs, &[], &start_dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let ready = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true, "{ready}");
    daemon.close_stdin();
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
    assert!(
        outcome.stderr.contains(" mcp_file_failed"),
        "stderr: {}",
        outcome.stderr
    );
    assert!(
        !outcome
            .stderr
            .contains(&start_dirs.data_dir.to_string_lossy().into_owned())
    );
    assert!(mcp_path(&start_dirs).is_dir());

    let put_dirs = dirs();
    let mut daemon = Daemon::spawn(&put_dirs, &[], &put_dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let ready = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true, "{ready}");
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"]
        .as_str()
        .expect("operator")
        .to_string();
    std::fs::remove_file(mcp_path(&put_dirs)).expect("remove mcp.json");
    std::fs::create_dir(mcp_path(&put_dirs)).expect("mcp.json directory");
    let response = put_settings(port, &operator, r#"{"mcpMode":"direct"}"#);
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(response.json(), json!({}));
    let snapshot = http::sync_request(
        port,
        "GET",
        "/v1/operator/snapshot",
        &http::headers(port, &operator),
        b"",
    );
    assert_eq!(snapshot.status, 200, "{}", snapshot.text());
    daemon.close_stdin();
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
    assert!(
        outcome.stderr.contains(" mcp_file_failed"),
        "stderr: {}",
        outcome.stderr
    );
}
