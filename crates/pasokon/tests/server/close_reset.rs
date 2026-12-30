use std::sync::Arc;
use std::time::{Duration, Instant};

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon_core::{ErrorCode, Limits};

use super::gated::GatedBackend;
use super::support::{limits, make_space, start_with_backend, wait_for};

#[tokio::test]
async fn close_keeps_the_limit_when_the_backend_hangs() {
    let fake = FakeBackend::new(65_536, 0);
    let backend = GatedBackend::new(fake);
    let harness = start_with_backend(Arc::new(backend.clone()), limits(5)).await;
    let id = make_space(&harness, "Hang").await;
    let gate = backend.gate_next(Op::Delete);
    let _delete = harness.hub.delete(id).await.expect("delete starts");
    gate.wait_entered().await;
    let started = Instant::now();
    harness.hub.close(Duration::from_millis(200)).await;
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(150), "elapsed {elapsed:?}");
    assert!(elapsed < Duration::from_secs(2), "elapsed {elapsed:?}");
    let snapshot = harness.hub.snapshot();
    let space = snapshot
        .spaces
        .into_iter()
        .find(|space| space.id == id)
        .expect("space still present while delete hangs");
    assert!(matches!(
        space.status,
        pasokon::daemon::SpaceStatus::Busy {
            op: pasokon::daemon::Operation::Delete,
            ..
        }
    ));
    gate.release();
    wait_for(
        || async {
            harness
                .hub
                .snapshot()
                .spaces
                .iter()
                .all(|space| space.id != id)
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    harness.hub.close(Duration::from_millis(100)).await;
}

#[tokio::test]
async fn close_lets_a_creating_reset_go_on() {
    let (harness, fake) = super::support::start_fake().await;
    let id = make_space(&harness, "Reset").await;
    let hold = fake.hold_create();
    let reset = harness.hub.reset(id).await.expect("reset starts");
    wait_for(
        || async {
            let status = harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == id)
                .map(|space| space.status);
            match status {
                Some(pasokon::daemon::SpaceStatus::Busy {
                    op: pasokon::daemon::Operation::Reset,
                    detail: Some(detail),
                }) if detail.fraction == Some(0.6) => Some(()),
                _ => None,
            }
        },
        Duration::from_secs(5),
    )
    .await;
    let closer = {
        let hub = harness.hub.clone();
        tokio::spawn(async move {
            hub.close(Duration::from_secs(5)).await;
        })
    };
    let defaults = Limits {
        max_running: 5,
        ..Limits::default()
    };
    loop {
        match harness.hub.set_limits(defaults) {
            Err(error) if error.code == ErrorCode::DaemonNotRunning => break,
            _ => tokio::task::yield_now().await,
        }
    }
    assert!(!closer.is_finished(), "reset is still creating");
    hold.release();
    tokio::time::timeout(Duration::from_secs(5), closer)
        .await
        .expect("close finishes after the reset")
        .expect("close task");
    reset.wait().await.expect("reset finishes");
    let view = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == id)
        .expect("reset space remains");
    assert_eq!(
        view.status,
        pasokon::daemon::SpaceStatus::Running,
        "reset space runs after close"
    );
}
