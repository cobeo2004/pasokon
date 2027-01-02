use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::backend::{SpaceBackend, SpaceRuntime};
use pasokon::daemon::{HostPorts, Hub};
use pasokon_core::{
    Backend, CoreError, ErrorCode, Guest, Lease, Power, Private, Runtime, SpaceId, SpaceRecord,
    State,
};
use tempfile::TempDir;

use crate::support::{
    ManualClock, TestBackend, create_desk, limits, open, open_with_backend, store, view,
};

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
    let mut perms = std::fs::metadata(&path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod script");
    path
}

fn tools(dir: &Path, name: &str, lsof: &str, ps: &str, limit: Duration) -> HostPorts {
    HostPorts::with_limit(
        script(dir, &format!("{name}-lsof"), lsof),
        script(dir, &format!("{name}-ps"), ps),
        limit,
    )
}

fn allowed(dir: &Path) -> HostPorts {
    tools(
        dir,
        "allowed",
        "printf 'p4242\\n'\nexit 0",
        "printf ' 4242 /opt/homebrew/bin/node\\n'\nexit 0",
        Duration::from_secs(5),
    )
}

fn blocked(dir: &Path) -> HostPorts {
    tools(
        dir,
        "blocked",
        "printf 'p4242\\n'\nexit 0",
        "printf ' 4242 /Applications/Orca.app/Contents/MacOS/Orca\\n'\nexit 0",
        Duration::from_secs(5),
    )
}

async fn free_port() -> u16 {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind");
    listener.local_addr().expect("addr").port()
}

#[tokio::test]
async fn host_ports_nobody_listening_is_ok_for_lsof_exit_zero_or_one_empty() {
    let root = TempDir::new().expect("temp");
    for (name, body) in [("one", "exit 1"), ("zero", "exit 0")] {
        let ports = tools(root.path(), name, body, "exit 2", Duration::from_secs(5));
        let port = free_port().await;
        assert_eq!(ports.check(port).await, Ok(()), "{name}");
    }
}

#[tokio::test]
async fn host_ports_allows_an_ordinary_owner_and_passes_exact_tool_arguments() {
    let root = TempDir::new().expect("temp");
    let lsof_log = root.path().join("lsof-args");
    let ps_log = root.path().join("ps-args");
    let lsof = format!(
        "printf '%s\\n' \"$*\" > '{}'\nprintf 'p4242\\n'\nexit 0",
        lsof_log.display()
    );
    let ps = format!(
        "printf '%s\\n' \"$*\" > '{}'\nprintf ' 4242 /opt/homebrew/bin/node\\n'\nexit 0",
        ps_log.display()
    );
    let ports = tools(root.path(), "args", &lsof, &ps, Duration::from_secs(5));
    assert_eq!(ports.check(5173).await, Ok(()));
    assert_eq!(
        std::fs::read_to_string(lsof_log).expect("lsof log"),
        "-nP -iTCP:5173 -sTCP:LISTEN -Fp\n"
    );
    assert_eq!(
        std::fs::read_to_string(ps_log).expect("ps log"),
        "-o pid=,comm= -p 4242\n"
    );
}

#[tokio::test]
async fn host_ports_refuses_protected_owners_and_any_owner_that_is_blocked() {
    let root = TempDir::new().expect("temp");
    let one = tools(
        root.path(),
        "one",
        "printf 'p11\\n'\nexit 0",
        "printf ' 11 /Applications/Docker.app/Contents/MacOS/com.docker.backend\\n'\nexit 0",
        Duration::from_secs(5),
    );
    let error = one.check(5173).await.expect_err("blocked owner");
    assert_eq!(error.code, ErrorCode::PortBlocked);
    assert_eq!(
        error.message,
        "Orca, Docker or another protected program uses this port, so it can't be opened."
    );
    let two = tools(
        root.path(),
        "two",
        "printf 'p11\\np22\\n'\nexit 0",
        "printf ' 11 /opt/homebrew/bin/node\\n 22 /usr/libexec/sshd-session\\n'\nexit 0",
        Duration::from_secs(5),
    );
    let error = two.check(5173).await.expect_err("one blocked owner");
    assert_eq!(error.code, ErrorCode::PortBlocked);
    assert_eq!(
        error.message,
        "Orca, Docker or another protected program uses this port, so it can't be opened."
    );
}

#[tokio::test]
async fn host_ports_refuses_a_hidden_listener_by_connecting_to_loopback() {
    let root = TempDir::new().expect("temp");
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let ports = tools(
        root.path(),
        "hidden",
        "exit 1",
        "exit 2",
        Duration::from_secs(5),
    );
    let error = ports.check(port).await.expect_err("hidden listener");
    assert_eq!(error.code, ErrorCode::PortBlocked);
    assert_eq!(
        error.message,
        "A system service uses this port, so it can't be opened."
    );
    drop(listener);
}

#[tokio::test]
async fn host_ports_fail_when_lsof_is_missing_bad_or_too_slow_or_ps_has_no_row() {
    let root = TempDir::new().expect("temp");
    let missing = HostPorts::with_limit(
        PathBuf::from("/dev/null/pasokon-lsof"),
        PathBuf::from("/dev/null/pasokon-ps"),
        Duration::from_secs(5),
    );
    let error = missing.check(5173).await.expect_err("missing lsof");
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The port could not be checked.");

    for (name, lsof) in [("exit2", "exit 2"), ("garbage", "echo nope\nexit 0")] {
        let ports = tools(root.path(), name, lsof, "exit 2", Duration::from_secs(5));
        let error = ports.check(5173).await.expect_err(name);
        assert_eq!(error.code, ErrorCode::BackendFailed);
        assert_eq!(error.message, "The port could not be checked.");
    }

    let no_row = tools(
        root.path(),
        "norow",
        "printf 'p4242\\n'\nexit 0",
        "exit 0",
        Duration::from_secs(5),
    );
    let error = no_row.check(5173).await.expect_err("ps without row");
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The port could not be checked.");

    let slow = tools(
        root.path(),
        "slow",
        "/bin/sleep 10",
        "exit 0",
        Duration::from_millis(150),
    );
    let started = Instant::now();
    let error = slow.check(5173).await.expect_err("hanging lsof");
    let elapsed = started.elapsed();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The port could not be checked.");
    assert!(elapsed >= Duration::from_millis(120), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
}

#[tokio::test]
async fn host_ports_real_tools_find_the_tests_own_listener() {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind");
    let port = listener.local_addr().expect("addr").port();
    assert_eq!(HostPorts::default().check(port).await, Ok(()));
    drop(listener);
}

struct Fixture {
    _state: TempDir,
    tools: TempDir,
    fake: FakeBackend,
    hub: Arc<Hub>,
}

async fn fixture() -> Fixture {
    let state = TempDir::new().expect("state dir");
    let tools_dir = TempDir::new().expect("tools dir");
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &state, limits(5), clock).await;
    hub.set_host_ports(allowed(tools_dir.path()));
    Fixture {
        _state: state,
        tools: tools_dir,
        fake,
        hub,
    }
}

async fn wait_host_port(fake: &FakeBackend, id: SpaceId, expected: Option<u16>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if fake.host_port(id) == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "host port did not reach {expected:?}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn wait_snapshot_port(hub: &Arc<Hub>, id: SpaceId, expected: Option<u16>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if view(hub, id).host_port == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "snapshot port did not reach {expected:?}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn open_switch_same_port_twice_and_close() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    let version = f.hub.version();
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    assert_eq!(view(&f.hub, id).host_port, Some(5173));
    assert_eq!(f.fake.host_port(id), Some(5173));
    assert!(f.hub.version() > version);
    assert_eq!(f.fake.host_port_calls(), vec![(id, Some(5173))]);

    let version = f.hub.version();
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    assert_eq!(f.hub.version(), version);
    assert_eq!(f.fake.host_port_calls(), vec![(id, Some(5173))]);

    assert_eq!(f.hub.open_port(id, 6000).await, Ok(()));
    assert_eq!(view(&f.hub, id).host_port, Some(6000));
    assert_eq!(f.fake.host_port(id), Some(6000));
    assert_eq!(
        f.fake.host_port_calls(),
        vec![(id, Some(5173)), (id, Some(6000))]
    );

    let version = f.hub.version();
    assert_eq!(f.hub.close_port(id).await, Ok(()));
    assert_eq!(view(&f.hub, id).host_port, None);
    assert_eq!(f.fake.host_port(id), None);
    assert!(f.hub.version() > version);
    assert_eq!(
        f.fake.host_port_calls(),
        vec![(id, Some(5173)), (id, Some(6000)), (id, None)]
    );
    let calls = f.fake.host_port_calls().len();
    assert_eq!(f.hub.close_port(id).await, Ok(()));
    assert_eq!(f.fake.host_port_calls().len(), calls);
}

#[tokio::test]
async fn open_refuses_unknown_remote_stopped_paused_and_busy_spaces() {
    let f = fixture().await;
    let unknown = SpaceId::from_bytes([7u8; 8]);
    let error = f.hub.open_port(unknown, 5173).await.expect_err("unknown");
    assert_eq!(error.code, ErrorCode::SpaceNotFound);

    let id = create_desk(&f.hub, "Desk").await;
    let error = f.hub.open_port(id, 80).await.expect_err("range");
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "The port must be from 1024 to 49151.");
    let error = f.hub.open_port(id, 2375).await.expect_err("reserved");
    assert_eq!(error.code, ErrorCode::PortBlocked);
    assert_eq!(error.message, "This port is reserved and can't be opened.");

    f.hub
        .stop(id)
        .await
        .expect("stop starts")
        .wait()
        .await
        .expect("stop finishes");
    let error = f.hub.open_port(id, 5173).await.expect_err("stopped");
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);
    assert_eq!(error.message, "The space is not running.");

    let paused = create_desk(&f.hub, "Paused").await;
    f.hub
        .pause(paused, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    let error = f.hub.open_port(paused, 5173).await.expect_err("paused");
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);

    let dir = TempDir::new().expect("remote dir");
    let remote_id = SpaceId::from_bytes([8u8; 8]);
    let mut state = State::new();
    state
        .add(SpaceRecord {
            id: remote_id,
            name: "Remote".to_string(),
            backend: Backend::Remote,
            guest: Guest::Linux,
            paused_by_person: false,
            binding: None,
            removed_workspace: None,
            lease: Lease::new(1_000),
            created_at: 1_000,
            last_active_at: 1_000,
            remote_address: Some(Private::new("http://127.0.0.1:3211/".to_string())),
            synced: None,
        })
        .expect("remote record");
    store(&dir).save(&state).expect("save state");
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(
        fake.clone(),
        &dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    hub.set_host_ports(allowed(f.tools.path()));
    let error = hub
        .open_port(remote_id, 5173)
        .await
        .expect_err("remote open");
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "This works only for computers on this Mac.");
    let error = hub.close_port(remote_id).await.expect_err("remote close");
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(fake.host_port_calls().is_empty());

    let state_dir = TempDir::new().expect("busy dir");
    let busy_fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(busy_fake.clone()));
    let busy = open_with_backend(
        backend.clone(),
        &state_dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    busy.set_host_ports(allowed(f.tools.path()));
    let busy_id = create_desk(&busy, "Busy").await;
    let hold = backend.hold_next(Op::Pause);
    let pause = busy.pause(busy_id, false).await.expect("pause starts");
    hold.entered().await;
    let error = busy.open_port(busy_id, 5173).await.expect_err("busy");
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    hold.release();
    pause.wait().await.expect("pause finishes");
}

#[tokio::test]
async fn a_failed_open_closes_and_answers_its_error() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    f.fake.fail_next(
        Op::SetHostPort,
        CoreError::new(ErrorCode::BackendFailed, "The port could not be opened."),
    );
    let error = f.hub.open_port(id, 5173).await.expect_err("failed open");
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The port could not be opened.");
    assert_eq!(view(&f.hub, id).host_port, None);
    assert_eq!(f.fake.host_port(id), None);
    assert_eq!(f.fake.host_port_calls(), vec![(id, Some(5173)), (id, None)]);
}

#[tokio::test]
async fn a_failed_close_stays_shown_and_a_later_refresh_closes_it() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    f.fake.fail_next(
        Op::SetHostPort,
        CoreError::new(ErrorCode::BackendFailed, "The port could not be closed."),
    );
    let error = f.hub.close_port(id).await.expect_err("failed close");
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The port could not be closed.");
    assert_eq!(view(&f.hub, id).host_port, Some(5173));
    assert_eq!(f.fake.host_port(id), Some(5173));
    f.hub.refresh().await;
    wait_host_port(&f.fake, id, None).await;
    wait_snapshot_port(&f.hub, id, None).await;
}

#[tokio::test]
async fn a_panicking_port_worker_releases_the_flag_and_the_next_refresh_closes_the_port() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    f.fake.fail_next(
        Op::SetHostPort,
        CoreError::new(ErrorCode::BackendFailed, "The port could not be closed."),
    );
    let _ = f.hub.close_port(id).await.expect_err("failed close");
    f.fake.panic_next(Op::SetHostPort);
    f.hub.refresh().await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while f.fake.host_port_calls().len() < 3 {
        assert!(
            Instant::now() < deadline,
            "worker did not panic in set_host_port"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(f.fake.host_port(id), Some(5173));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        f.hub.refresh().await;
        if f.fake.host_port(id).is_none() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "port stayed stuck after a panicking worker"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    wait_snapshot_port(&f.hub, id, None).await;
}

#[tokio::test]
async fn stop_restart_reset_and_delete_close_before_the_backend_call() {
    for op in ["stop", "restart", "reset", "delete"] {
        let f = fixture().await;
        let id = create_desk(&f.hub, "Desk").await;
        assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
        let before = f.fake.calls().len();
        match op {
            "stop" => f
                .hub
                .stop(id)
                .await
                .expect("stop")
                .wait()
                .await
                .expect("stop done"),
            "restart" => f
                .hub
                .restart(id)
                .await
                .expect("restart")
                .wait()
                .await
                .expect("restart done"),
            "reset" => f
                .hub
                .reset(id)
                .await
                .expect("reset")
                .wait()
                .await
                .expect("reset done"),
            _ => f
                .hub
                .delete(id)
                .await
                .expect("delete")
                .wait()
                .await
                .expect("delete done"),
        }
        let calls = &f.fake.calls()[before..];
        let close = calls
            .iter()
            .position(|(call_op, space)| *call_op == Op::SetHostPort && *space == Some(id))
            .expect("close call");
        let backend_op = if op == "stop" || op == "restart" {
            Op::Stop
        } else {
            Op::Delete
        };
        let backend = calls
            .iter()
            .position(|(call_op, space)| *call_op == backend_op && *space == Some(id))
            .expect("backend call");
        assert!(close < backend, "{op}: {calls:?}");
        assert_eq!(f.fake.host_port(id), None, "{op}");
        if op == "delete" {
            assert!(f.hub.snapshot().spaces.iter().all(|space| space.id != id));
        } else {
            assert_eq!(view(&f.hub, id).host_port, None, "{op}");
        }
    }
}

#[tokio::test]
async fn stop_goes_on_when_closing_fails_and_drops_the_entry() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    f.fake.fail_next(
        Op::SetHostPort,
        CoreError::new(ErrorCode::BackendFailed, "The port could not be closed."),
    );
    f.hub
        .stop(id)
        .await
        .expect("stop starts")
        .wait()
        .await
        .expect("stop goes on");
    assert_eq!(
        view(&f.hub, id).status,
        pasokon::daemon::SpaceStatus::Stopped
    );
    assert_eq!(view(&f.hub, id).host_port, None);
    assert_eq!(f.fake.host_port(id), Some(5173));
}

#[tokio::test]
async fn a_stop_that_begins_while_an_open_is_held_ends_with_the_port_closed() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    let guard = f.fake.hold_set_host_port();
    let opening = {
        let hub = Arc::clone(&f.hub);
        tokio::spawn(async move { hub.open_port(id, 5173).await })
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while f.fake.host_port_calls().is_empty() {
        assert!(Instant::now() < deadline, "open did not reach the backend");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let stop = f.hub.stop(id).await.expect("stop begins");
    drop(guard);
    let opened = opening.await.expect("join open");
    assert_eq!(
        opened.expect_err("open is refused").code,
        ErrorCode::SpaceBusy
    );
    stop.wait().await.expect("stop finishes");
    assert_eq!(f.fake.host_port(id), None);
    assert_eq!(view(&f.hub, id).host_port, None);
}

async fn saved_running_desk(dir: &TempDir, fake: &FakeBackend) -> SpaceId {
    let hub = open(
        fake.clone(),
        dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    let id = create_desk(&hub, "Desk").await;
    fake.set_host_port(id, Some(5173))
        .await
        .expect("direct port");
    id
}

#[tokio::test]
async fn service_start_closes_running_and_paused_containers() {
    let dir = TempDir::new().expect("dir");
    let fake = FakeBackend::new(8_192, 0);
    let setup = open(
        fake.clone(),
        &dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    let first = create_desk(&setup, "First").await;
    let second = create_desk(&setup, "Second").await;
    fake.set_host_port(first, Some(5173))
        .await
        .expect("direct port");
    fake.set_host_port(second, Some(6000))
        .await
        .expect("direct port");
    setup
        .pause(second, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    assert_eq!(
        view(&setup, second).status,
        pasokon::daemon::SpaceStatus::Paused { by_person: false }
    );
    drop(setup);
    assert_eq!(fake.host_port(first), Some(5173));
    assert_eq!(fake.host_port(second), Some(6000));
    let restarted = open(
        fake.clone(),
        &dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    wait_host_port(&fake, first, None).await;
    wait_host_port(&fake, second, None).await;
    wait_snapshot_port(&restarted, first, None).await;
    wait_snapshot_port(&restarted, second, None).await;
}

#[tokio::test]
async fn service_start_tries_a_failed_close_again_on_the_next_refresh() {
    let dir = TempDir::new().expect("dir");
    let fake = FakeBackend::new(8_192, 0);
    let id = saved_running_desk(&dir, &fake).await;
    fake.fail_next(
        Op::SetHostPort,
        CoreError::new(ErrorCode::BackendFailed, "The port could not be closed."),
    );
    let hub = open(
        fake.clone(),
        &dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while fake.host_port_calls().len() < 2 {
        assert!(Instant::now() < deadline, "startup close did not run");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(fake.host_port(id), Some(5173));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        hub.refresh().await;
        if fake.host_port(id).is_none() {
            break;
        }
        assert!(Instant::now() < deadline, "retry never closed the port");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    wait_snapshot_port(&hub, id, None).await;
}

#[tokio::test]
async fn service_start_does_not_delay_opening_the_hub() {
    let dir = TempDir::new().expect("dir");
    let fake = FakeBackend::new(8_192, 0);
    let id = saved_running_desk(&dir, &fake).await;
    let guard = fake.hold_set_host_port();
    let started = Instant::now();
    let hub = open(
        fake.clone(),
        &dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(2), "open took {elapsed:?}");
    assert_eq!(fake.host_port(id), Some(5173));
    drop(guard);
    wait_host_port(&fake, id, None).await;
    wait_snapshot_port(&hub, id, None).await;
}

#[tokio::test]
async fn service_start_closes_orphans_with_readable_ids_too() {
    let dir = TempDir::new().expect("dir");
    let fake = FakeBackend::new(8_192, 0);
    let id = SpaceId::from_bytes([0x44; 8]);
    fake.add(SpaceRuntime {
        runtime: Runtime {
            runtime_id: "rt-orphan".to_string(),
            name: id.container_name(),
            power: Power::Running,
            created_at: Some(1_000),
        },
        memory_mb: 2_048,
    });
    fake.set_host_port(id, Some(5173))
        .await
        .expect("direct port");
    let hub = open(
        fake.clone(),
        &dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    wait_host_port(&fake, id, None).await;
    assert_eq!(hub.snapshot().spaces.len(), 0);
}

#[tokio::test]
async fn open_and_create_mark_the_space_checked() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    f.hub.refresh().await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(f.fake.host_port_calls().is_empty());
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    f.hub.refresh().await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(f.fake.host_port_calls(), vec![(id, Some(5173))]);
    assert_eq!(f.fake.host_port(id), Some(5173));
}

#[tokio::test]
async fn recheck_closes_a_port_when_a_blocked_program_takes_it_and_ignores_unrunnable_checks() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    f.hub.set_host_ports(blocked(f.tools.path()));
    f.hub.refresh().await;
    wait_host_port(&f.fake, id, None).await;
    wait_snapshot_port(&f.hub, id, None).await;

    f.hub.set_host_ports(allowed(f.tools.path()));
    assert_eq!(f.hub.open_port(id, 5174).await, Ok(()));
    f.hub.set_host_ports(HostPorts::missing());
    f.hub.refresh().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(f.fake.host_port(id), Some(5174));
    assert_eq!(view(&f.hub, id).host_port, Some(5174));
}

#[tokio::test]
async fn pause_keeps_the_port_and_resume_keeps_it() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    f.hub
        .pause(id, false)
        .await
        .expect("pause")
        .wait()
        .await
        .expect("pause done");
    assert_eq!(f.fake.host_port(id), Some(5173));
    assert_eq!(view(&f.hub, id).host_port, Some(5173));
    f.hub
        .start(id)
        .await
        .expect("start")
        .wait()
        .await
        .expect("start done");
    assert_eq!(f.fake.host_port(id), Some(5173));
    assert_eq!(view(&f.hub, id).host_port, Some(5173));
    assert!(
        f.fake
            .host_port_calls()
            .iter()
            .all(|(_, port)| port.is_some())
    );
}

#[tokio::test]
async fn take_control_and_hand_back_change_nothing() {
    let f = fixture().await;
    let id = create_desk(&f.hub, "Desk").await;
    assert_eq!(f.hub.open_port(id, 5173).await, Ok(()));
    let calls = f.fake.host_port_calls();
    let taken = f.hub.take(id).await.expect("take");
    f.hub
        .hand_back(id, taken.epoch, Some(Private::new("back")))
        .expect("hand back");
    assert_eq!(f.fake.host_port(id), Some(5173));
    assert_eq!(view(&f.hub, id).host_port, Some(5173));
    assert_eq!(f.fake.host_port_calls(), calls);
}

#[tokio::test]
async fn hub_close_closes_all_ports() {
    let f = fixture().await;
    let one = create_desk(&f.hub, "One").await;
    let two = create_desk(&f.hub, "Two").await;
    assert_eq!(f.hub.open_port(one, 5173).await, Ok(()));
    assert_eq!(f.hub.open_port(two, 6000).await, Ok(()));
    f.hub.close(Duration::from_secs(30)).await;
    assert_eq!(f.fake.host_port(one), None);
    assert_eq!(f.fake.host_port(two), None);
    assert!(
        f.fake
            .host_port_calls()
            .iter()
            .filter(|(_, port)| port.is_none())
            .count()
            >= 2
    );
}

#[tokio::test]
async fn hub_close_is_not_held_over_three_seconds_by_a_hanging_backend() {
    let f = fixture().await;
    let one = create_desk(&f.hub, "One").await;
    let two = create_desk(&f.hub, "Two").await;
    assert_eq!(f.hub.open_port(one, 5173).await, Ok(()));
    assert_eq!(f.hub.open_port(two, 6000).await, Ok(()));
    let guard = f.fake.hold_set_host_port();
    let started = Instant::now();
    f.hub.close(Duration::from_secs(30)).await;
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(2_500),
        "close ended too soon: {elapsed:?}"
    );
    assert!(elapsed < Duration::from_secs(4), "close waited {elapsed:?}");
    let closes = f
        .fake
        .host_port_calls()
        .iter()
        .filter(|(_, port)| port.is_none())
        .count();
    assert_eq!(closes, 2);
    drop(guard);
}
#[tokio::test]
async fn port_logs_never_contain_the_port_pid_or_program_path() {
    let state = TempDir::new().expect("state");
    let tools_dir = TempDir::new().expect("tools");
    let host_ports = tools(
        tools_dir.path(),
        "privacy",
        "printf 'p424242\\n'\nexit 0",
        "printf ' 424242 /Users/private/PORT_PATH_MARKER/node\\n'\nexit 0",
        Duration::from_secs(5),
    );
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(
        fake.clone(),
        &state,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    hub.set_host_ports(host_ports);
    let id = create_desk(&hub, "Desk").await;
    pasokon::daemon::log::capture_start();
    assert_eq!(hub.open_port(id, 34567).await, Ok(()));
    fake.fail_next(
        Op::SetHostPort,
        CoreError::new(ErrorCode::BackendFailed, "The port could not be closed."),
    );
    let _ = hub.close_port(id).await.expect_err("failed close");
    assert_eq!(hub.close_port(id).await, Ok(()));
    let lines = pasokon::daemon::log::capture_take();
    let id_text = id.to_string();
    let mut mine = 0;
    for line in &lines {
        if !line.ends_with(&id_text) {
            continue;
        }
        mine += 1;
        let parts: Vec<&str> = line.split(' ').collect();
        assert_eq!(parts.len(), 3, "{line}");
        assert!(
            matches!(
                parts[1],
                "port_opened" | "port_closed" | "port_close_failed"
            ),
            "{line}"
        );
        assert!(!line.contains("34567"), "{line}");
        assert!(!line.contains("424242"), "{line}");
        assert!(!line.contains("PORT_PATH_MARKER"), "{line}");
    }
    assert!(mine >= 3, "expected port events in {lines:?}");
}
