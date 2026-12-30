use std::io::Write;
use std::os::unix::net::UnixListener;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::http;
use super::support::{Daemon, VALID_LINE, dirs, read_json};

static HUNG_LOCK: Mutex<()> = Mutex::new(());

fn lock_hung() -> std::sync::MutexGuard<'static, ()> {
    match HUNG_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn hung_socket(temp: &TempDir) -> String {
    let path = temp.path().join("hung-docker.sock");
    let listener = UnixListener::bind(&path).expect("bind hung docker socket");
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => held.push(stream),
                Err(_) => break,
            }
        }
    });
    format!("unix://{}", path.display())
}

#[test]
fn a_hung_docker_still_prints_ready_within_eight_seconds_and_reports_backend_error() {
    let _guard = lock_hung();
    let dirs = dirs();
    let hung = hung_socket(&dirs.temp);
    let mut daemon = Daemon::spawn(&dirs, &[], &hung);
    let started = Instant::now();
    daemon.send_line(VALID_LINE);
    let line = daemon.read_line(Duration::from_secs(15));
    let ready = read_json(&line);
    assert_eq!(ready["ready"], true, "line: {line}");
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "ready took {:?}",
        started.elapsed()
    );
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"].as_str().expect("operator token");
    let snapshot = http::sync_request(
        port,
        "GET",
        "/v1/operator/snapshot",
        &http::headers(port, operator),
        b"",
    );
    assert_eq!(snapshot.status, 200, "body: {}", snapshot.text());
    assert_eq!(
        snapshot.json()["snapshot"]["backendError"],
        "Docker is not answering."
    );
    daemon.close_stdin();
    let outcome = daemon.finish(Duration::from_secs(10));
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
}

#[test]
fn stopping_before_ready_exits_zero_quickly_and_frees_the_lock() {
    let _guard = lock_hung();
    for trigger in ["stdin", "TERM"] {
        let dirs = dirs();
        let hung = hung_socket(&dirs.temp);
        let mut daemon = Daemon::spawn(&dirs, &[], &hung);
        let lock = dirs.data_dir.join("daemon.lock");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !lock.exists() {
            assert!(Instant::now() < deadline, "daemon did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        daemon.send_line(VALID_LINE);
        std::thread::sleep(Duration::from_secs(1));
        let started = Instant::now();
        match trigger {
            "stdin" => daemon.close_stdin(),
            signal => daemon.signal(signal),
        }
        let outcome = daemon.finish(Duration::from_secs(3));
        assert_eq!(
            outcome.code,
            Some(0),
            "trigger {trigger}; stderr: {}",
            outcome.stderr
        );
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "trigger {trigger} took {:?}",
            started.elapsed()
        );
        assert!(
            outcome.extra_stdout.is_empty(),
            "trigger {trigger}: {:?}",
            outcome.extra_stdout
        );
        assert!(
            !dirs.data_dir.join("daemon.json").exists(),
            "trigger {trigger}"
        );

        let mut second = Daemon::spawn(&dirs, &[], &dirs.docker_host);
        second.send_line(VALID_LINE);
        let second_ready = read_json(&second.read_line(Duration::from_secs(20)));
        assert_eq!(second_ready["ready"], true, "trigger {trigger}");
        second.close_stdin();
        let second_outcome = second.finish(Duration::from_secs(5));
        assert_eq!(
            second_outcome.code,
            Some(0),
            "trigger {trigger}; stderr: {}",
            second_outcome.stderr
        );
    }
}

#[test]
fn a_second_sigterm_while_a_create_is_cancelled_exits_one_at_once() {
    let _guard = lock_hung();
    let dirs = dirs();
    let hung = hung_socket(&dirs.temp);
    let mut daemon = Daemon::spawn(&dirs, &[], &hung);
    daemon.send_line(VALID_LINE);
    let ready = read_json(&daemon.read_line(Duration::from_secs(20)));
    assert_eq!(ready["ready"], true);
    let port = ready["port"].as_u64().expect("port") as u16;
    let operator = ready["operatorToken"].as_str().expect("operator token");

    let bytes = http::encode(
        "POST",
        "/v1/operator/spaces",
        &http::headers(port, operator),
        br#"{"name":"Hung","workspace":null}"#,
    );
    let mut request = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
    request.write_all(&bytes).expect("write create request");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let snapshot = http::sync_request(
            port,
            "GET",
            "/v1/operator/snapshot",
            &http::headers(port, operator),
            b"",
        );
        assert_eq!(snapshot.status, 200, "body: {}", snapshot.text());
        let busy = snapshot.json()["snapshot"]["spaces"]
            .as_array()
            .is_some_and(|spaces| {
                spaces.iter().any(|space| {
                    space["status"]["kind"] == "busy" && space["status"]["op"] == "create"
                })
            });
        if busy {
            break;
        }
        assert!(Instant::now() < deadline, "create did not start");
        std::thread::sleep(Duration::from_millis(20));
    }

    daemon.signal("TERM");
    let info = dirs.data_dir.join("daemon.json");
    let deadline = Instant::now() + Duration::from_secs(2);
    while info.exists() {
        assert!(Instant::now() < deadline, "daemon.json was not removed");
        std::thread::sleep(Duration::from_millis(10));
    }
    let started = Instant::now();
    daemon.signal("TERM");
    let outcome = daemon.finish(Duration::from_secs(3));
    assert_eq!(outcome.code, Some(1), "stderr: {}", outcome.stderr);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "second signal took {:?}",
        started.elapsed()
    );
    drop(request);
}
