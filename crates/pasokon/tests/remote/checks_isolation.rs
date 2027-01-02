use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cua_spacesd_client::testing::{Fault, FaultProxy};
use pasokon::backend::fake::Op;
use pasokon::daemon::SpaceStatus;
use pasokon_core::{CoreError, ErrorCode, Limits};

use crate::support::{Harness, TOKEN, mock_with_token};
use crate::wait::wait_until;

#[tokio::test]
async fn a_slow_remote_does_not_delay_docker_or_a_second_remote() {
    let h = Harness::start().await;
    let slow_mock = mock_with_token(TOKEN).await;
    let fast_mock = mock_with_token(TOKEN).await;
    let proxy = FaultProxy::start(slow_mock.addr).await;
    let slow = h.create_remote("Slow", &proxy.url(), TOKEN).await;
    let fast = h.create_remote("Fast", &fast_mock.url(), TOKEN).await;
    proxy.set(Fault::Blackhole);
    let fast_before = fast_mock
        .state
        .observed
        .grpc_requests
        .load(Ordering::SeqCst);
    h.clock.advance(15_000);
    let tick_started = Instant::now();
    h.hub.tick(h.clock.now_ms()).await;
    assert!(tick_started.elapsed() < Duration::from_millis(200));
    assert!(h.hub.remote_round_running());
    let started = Instant::now();
    wait_until(
        || async {
            (fast_mock
                .state
                .observed
                .grpc_requests
                .load(Ordering::SeqCst)
                > fast_before)
                .then_some(())
        },
        Duration::from_millis(400),
    )
    .await;
    assert!(started.elapsed() < Duration::from_millis(400));
    assert!(
        h.hub.remote_round_running(),
        "the slow remote was still pending"
    );
    let refresh_started = Instant::now();
    h.hub.refresh().await;
    assert!(refresh_started.elapsed() < Duration::from_millis(300));
    wait_until(
        || async { (!h.hub.remote_round_running()).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(h.status(slow), SpaceStatus::Running);
    assert_eq!(h.status(fast), SpaceStatus::Running);
}

#[tokio::test]
async fn docker_refresh_and_failure_keep_the_remote_running() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;
    let docker = h.create_docker("Docker").await;
    h.hub
        .stop(docker)
        .await
        .expect("stop starts")
        .wait()
        .await
        .expect("stop finishes");
    h.hub.refresh().await;
    assert_eq!(h.status(id), SpaceStatus::Running);
    h.fake.fail_next(
        Op::List,
        CoreError::new(ErrorCode::BackendFailed, "Docker is not answering."),
    );
    h.hub.refresh().await;
    assert_eq!(
        h.hub.snapshot().backend_error.as_deref(),
        Some("Docker is not answering.")
    );
    assert_eq!(h.status(id), SpaceStatus::Running);
    assert_eq!(h.view(id).memory_mb, 0);
}

#[tokio::test]
async fn a_remote_is_never_paused_when_idle_and_never_counts_as_running() {
    let h = Harness::with_limits(Limits {
        max_running: 3,
        idle_suspend_minutes: 1,
        ..Limits::default()
    })
    .await;
    let mock = mock_with_token(TOKEN).await;
    let remote = h.create_remote("Remote", &mock.url(), TOKEN).await;
    let docker = h.create_docker("Docker").await;
    let snapshot = h.hub.snapshot();
    assert_eq!(snapshot.running, 1, "only Docker counts as running");
    assert_eq!(h.status(remote), SpaceStatus::Running);
    assert_eq!(h.view(remote).memory_mb, 0);
    assert!(h.view(docker).memory_mb > 0);

    h.clock.advance(5 * 60_000);
    h.hub.tick(h.clock.now_ms()).await;
    wait_until(
        || async {
            matches!(h.status(docker), SpaceStatus::Paused { by_person: false }).then_some(())
        },
        Duration::from_secs(2),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(h.status(remote), SpaceStatus::Running);
    assert!(
        !h.fake
            .calls()
            .iter()
            .any(|(op, space)| *op == Op::Pause && *space == Some(remote))
    );
}
