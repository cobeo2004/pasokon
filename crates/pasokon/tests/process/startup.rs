use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use serde_json::{Value, json};

use super::http;
use super::support::{Daemon, VALID_LINE, dirs, read_json};

const READY_TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(15);

fn mode(path: &std::path::Path) -> u32 {
    let metadata = std::fs::metadata(path).expect("metadata");
    metadata.permissions().mode() & 0o777
}

fn is_hex_token(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[test]
fn ready_line_modes_daemon_json_and_missing_docker_snapshot() {
    let dirs = dirs();
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let line = daemon.read_line(READY_TIMEOUT);
    let ready = read_json(&line);
    assert_eq!(ready["ready"], true, "line: {line}");
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"].as_str().expect("operator token");
    assert!(is_hex_token(operator));
    assert_eq!(
        ready,
        json!({
            "ready": true,
            "port": port,
            "operatorToken": operator,
            "version": "0.1.0",
            "protocol": 1
        })
    );

    assert_eq!(mode(&dirs.data_dir), 0o700);
    assert_eq!(mode(&dirs.data_dir.join("cua")), 0o700);
    assert_eq!(mode(&dirs.data_dir.join("daemon.lock")), 0o600);
    let info_path = dirs.data_dir.join("daemon.json");
    assert_eq!(mode(&info_path), 0o600);
    let info_text = std::fs::read_to_string(&info_path).expect("daemon.json");
    let info = read_json(&info_text);
    let agent = info["token"].as_str().expect("agent token").to_string();
    assert!(is_hex_token(&agent));
    assert_ne!(agent, operator);
    assert!(!info_text.contains(operator));
    assert_eq!(
        info,
        json!({
            "port": port,
            "pid": daemon.pid,
            "version": "0.1.0",
            "protocol": 1,
            "token": agent
        })
    );

    let agent_response = http::sync_request(
        port,
        "GET",
        "/v1/agent/info",
        &http::headers(port, &agent),
        b"",
    );
    assert_eq!(agent_response.status, 200, "{}", agent_response.text());
    assert_eq!(agent_response.header("cache-control"), Some("no-store"));
    assert_eq!(
        agent_response.json(),
        json!({"version": "0.1.0", "protocol": 1})
    );

    let snapshot_response = http::sync_request(
        port,
        "GET",
        "/v1/operator/snapshot",
        &http::headers(port, operator),
        b"",
    );
    assert_eq!(
        snapshot_response.status,
        200,
        "{}",
        snapshot_response.text()
    );
    assert_eq!(snapshot_response.header("cache-control"), Some("no-store"));
    let snapshot = snapshot_response.json();
    assert!(
        snapshot["snapshot"]["backendError"].is_string(),
        "snapshot: {snapshot}"
    );
    assert_eq!(snapshot["snapshot"]["running"], 0);
    assert_eq!(snapshot["snapshot"]["maxRunning"], 3);
    assert_eq!(snapshot["snapshot"]["stateSetAside"], false);
    assert_eq!(snapshot["snapshot"]["spaces"], json!([]));
    assert_eq!(snapshot["snapshot"]["orphans"], json!([]));

    daemon.close_stdin();
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
    assert!(
        outcome.extra_stdout.is_empty(),
        "{:?}",
        outcome.extra_stdout
    );
    assert!(!info_path.exists(), "daemon.json must be removed");
    let state_path = dirs.data_dir.join("state.json");
    assert_eq!(mode(&state_path), 0o600);
    assert!(outcome.stderr.contains(" start"));
    assert!(outcome.stderr.contains(" ready"));
    assert!(outcome.stderr.contains(" close"));
    assert!(!outcome.stderr.contains(operator));
    assert!(!outcome.stderr.contains(&agent));
}

#[test]
fn caller_cua_environment_does_not_get_through() {
    let dirs = dirs();
    let extra = [
        ("CUA_HOME", "/definitely/not/the/data/cua"),
        ("CUA_API_KEY", "caller-api-key-secret"),
        ("CUA_RUNTIME_CONTAINER", "caller-container"),
        ("CUA_RUNTIME_LINUX", "caller-linux"),
        ("CUA_TELEMETRY", "1"),
        ("DO_NOT_TRACK", "0"),
    ];
    let mut daemon = Daemon::spawn(&dirs, &extra, &dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let line = daemon.read_line(READY_TIMEOUT);
    let ready: Value = read_json(&line);
    assert_eq!(ready["ready"], true, "line: {line}");
    daemon.close_stdin();
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
    assert!(!outcome.stderr.contains("caller-api-key-secret"));
}
