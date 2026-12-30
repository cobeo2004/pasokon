use std::time::{Duration, Instant};

use super::http;
use super::support::{Daemon, VALID_LINE, dirs, read_json};

const READY_TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(15);

#[test]
fn stdin_sigterm_and_sigint_each_exit_zero_and_remove_daemon_file() {
    for trigger in ["stdin", "TERM", "INT"] {
        let dirs = dirs();
        let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
        daemon.send_line(VALID_LINE);
        let ready = read_json(&daemon.read_line(READY_TIMEOUT));
        assert_eq!(ready["ready"], true, "trigger {trigger}");
        let info_path = dirs.data_dir.join("daemon.json");
        assert!(info_path.exists(), "trigger {trigger}");
        match trigger {
            "stdin" => daemon.close_stdin(),
            signal => daemon.signal(signal),
        }
        let outcome = daemon.finish(EXIT_TIMEOUT);
        assert_eq!(
            outcome.code,
            Some(0),
            "trigger {trigger}; stderr: {}",
            outcome.stderr
        );
        assert!(
            outcome.extra_stdout.is_empty(),
            "trigger {trigger}: {:?}",
            outcome.extra_stdout
        );
        assert!(
            !info_path.exists(),
            "trigger {trigger}: daemon.json must be removed"
        );
    }
}

#[test]
fn a_second_daemon_is_refused() {
    let dirs = dirs();
    let mut first = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    first.send_line(VALID_LINE);
    let ready = read_json(&first.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true);

    let mut second = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    second.send_line(VALID_LINE);
    let line = second.read_line(READY_TIMEOUT);
    let refused = read_json(&line);
    assert_eq!(refused["ready"], false, "line: {line}");
    assert_eq!(
        refused["error"]["message"],
        "Another pasokon service is already running."
    );
    let outcome = second.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);

    first.close_stdin();
    let first_outcome = first.finish(EXIT_TIMEOUT);
    assert_eq!(
        first_outcome.code,
        Some(0),
        "stderr: {}",
        first_outcome.stderr
    );
}

#[test]
fn a_new_daemon_takes_over_while_the_old_one_closes() {
    let dirs = dirs();
    let mut old = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    old.send_line(VALID_LINE);
    let old_ready = read_json(&old.read_line(READY_TIMEOUT));
    assert_eq!(old_ready["ready"], true);

    old.signal("TERM");
    let mut new = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    new.send_line(VALID_LINE);
    let new_ready = read_json(&new.read_line(READY_TIMEOUT));
    assert_eq!(new_ready["ready"], true, "new ready: {new_ready:?}");
    assert!(new_ready["port"].as_u64().is_some());

    let old_outcome = old.finish(EXIT_TIMEOUT);
    assert_eq!(old_outcome.code, Some(0), "stderr: {}", old_outcome.stderr);
    assert!(dirs.data_dir.join("daemon.json").exists());
    new.close_stdin();
    let new_outcome = new.finish(EXIT_TIMEOUT);
    assert_eq!(new_outcome.code, Some(0), "stderr: {}", new_outcome.stderr);
    assert!(!dirs.data_dir.join("daemon.json").exists());
}

#[test]
fn a_waiting_snapshot_answers_at_once_when_stdin_closes() {
    let dirs = dirs();
    let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    daemon.send_line(VALID_LINE);
    let ready = read_json(&daemon.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true);
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"].as_str().expect("operator");
    let response = http::sync_request(
        port,
        "GET",
        "/v1/operator/snapshot",
        &http::headers(port, operator),
        b"",
    );
    assert_eq!(response.status, 200);
    let version = response.json()["version"].as_u64().expect("version");
    let (tx, rx) = std::sync::mpsc::channel();
    let headers = http::headers(port, operator);
    let target = format!("/v1/operator/snapshot?after={version}&waitMs=5000");
    std::thread::spawn(move || {
        let response = http::sync_request(port, "GET", &target, &headers, b"");
        let _ = tx.send(response);
    });
    std::thread::sleep(Duration::from_millis(200));
    let started = Instant::now();
    daemon.close_stdin();
    let response = rx
        .recv_timeout(Duration::from_secs(3))
        .expect("long poll answers on shutdown");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "shutdown took {:?}",
        started.elapsed()
    );
    assert_eq!(response.status, 200, "body: {}", response.text());
    let answered = response.json()["version"].as_u64().expect("version");
    assert!(
        answered == version || answered == version.saturating_add(1),
        "answered version {answered}, original {version}"
    );
    let outcome = daemon.finish(EXIT_TIMEOUT);
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
}
