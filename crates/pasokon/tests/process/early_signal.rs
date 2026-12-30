use std::time::{Duration, Instant};

use super::http;
use super::support::{Daemon, VALID_LINE, dirs, read_json};

const SIGTERM: i32 = 15;
const READY_TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(2);

fn wait_for_file(path: &std::path::Path, deadline: Duration) {
    let started = Instant::now();
    while !path.exists() {
        assert!(
            started.elapsed() < deadline,
            "{} did not appear",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_start_line(daemon: &Daemon, deadline: Duration) {
    let started = Instant::now();
    while !daemon.stderr_so_far().contains(" start") {
        assert!(started.elapsed() < deadline, "daemon did not log start");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn assert_killed_quickly(outcome: &super::support::Outcome, started: Instant) {
    assert_eq!(outcome.code, None, "stderr: {}", outcome.stderr);
    assert_eq!(outcome.signal, Some(SIGTERM), "stderr: {}", outcome.stderr);
    assert!(
        outcome.extra_stdout.is_empty(),
        "{:?}",
        outcome.extra_stdout
    );
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn sigterm_while_another_service_holds_the_lock_ends_the_waiter_at_once() {
    let dirs = dirs();
    let mut first = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    first.send_line(VALID_LINE);
    let ready = read_json(&first.read_line(READY_TIMEOUT));
    assert_eq!(ready["ready"], true);
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"].as_str().expect("operator token");

    let second = Daemon::spawn(&dirs, &[], &dirs.docker_host);
    wait_for_start_line(&second, Duration::from_secs(10));
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    second.signal("TERM");
    let outcome = second.finish(EXIT_TIMEOUT);
    assert_killed_quickly(&outcome, started);

    let snapshot = http::sync_request(
        port,
        "GET",
        "/v1/operator/snapshot",
        &http::headers(port, operator),
        b"",
    );
    assert_eq!(snapshot.status, 200, "body: {}", snapshot.text());

    first.close_stdin();
    let first_outcome = first.finish(READY_TIMEOUT);
    assert_eq!(
        first_outcome.code,
        Some(0),
        "stderr: {}",
        first_outcome.stderr
    );
}

#[test]
fn sigterm_while_waiting_for_settings_ends_at_once_and_frees_the_lock() {
    for case in ["none", "half"] {
        let dirs = dirs();
        let mut daemon = Daemon::spawn(&dirs, &[], &dirs.docker_host);
        wait_for_file(&dirs.data_dir.join("daemon.lock"), Duration::from_secs(10));
        if case == "half" {
            daemon.send_raw("{\"protocol\":1,\"settings\":{");
            std::thread::sleep(Duration::from_millis(100));
        }
        let started = Instant::now();
        daemon.signal("TERM");
        let outcome = daemon.finish(EXIT_TIMEOUT);
        assert_killed_quickly(&outcome, started);
        assert!(!dirs.data_dir.join("daemon.json").exists(), "case: {case}");

        let mut second = Daemon::spawn(&dirs, &[], &dirs.docker_host);
        second.send_line(VALID_LINE);
        let ready = read_json(&second.read_line(READY_TIMEOUT));
        assert_eq!(ready["ready"], true, "case: {case}");
        second.close_stdin();
        let second_outcome = second.finish(READY_TIMEOUT);
        assert_eq!(
            second_outcome.code,
            Some(0),
            "case: {case}; stderr: {}",
            second_outcome.stderr
        );
    }
}
