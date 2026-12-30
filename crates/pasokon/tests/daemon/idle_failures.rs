use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Operation, SpaceStatus};
use pasokon_core::{CoreError, ErrorCode, Limits};

use crate::support::{
    ManualClock, TestBackend, create_desk, limits, open, open_with_backend, status, view,
};

fn idle_limits() -> Limits {
    Limits {
        max_running: 3,
        idle_suspend_minutes: 1,
        ..Limits::default()
    }
}

#[tokio::test]
async fn failed_running_desktop_is_idled_and_keeps_its_earlier_failure() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, idle_limits(), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    fake.fail_next(
        Op::Stop,
        CoreError::new(ErrorCode::BackendFailed, "stop failed"),
    );
    let _ = hub.stop(id).await.unwrap().wait().await;
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "stop failed".to_string(),
        }
    );
    assert_eq!(hub.snapshot().running, 1);

    clock.set(180_000);
    fake.fail_next(
        Op::Pause,
        CoreError::new(ErrorCode::BackendFailed, "pause failed"),
    );
    hub.tick(180_000).await;
    for _ in 0..500 {
        if view(&hub, id).last_active_at == 180_000 {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "stop failed".to_string(),
        }
    );
    assert_eq!(view(&hub, id).last_active_at, 180_000);
    assert_eq!(hub.snapshot().running, 1);

    clock.set(240_000);
    hub.tick(240_000).await;
    for _ in 0..500 {
        if status(&hub, id) == (SpaceStatus::Paused { by_person: false }) {
            assert_eq!(hub.snapshot().running, 0);
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("desktop did not pause after the idle retry");
}

#[tokio::test]
async fn snapshot_running_counts_failed_and_busy_desktops_by_real_power() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fake.fail_next(
        Op::Stop,
        CoreError::new(ErrorCode::BackendFailed, "stop failed"),
    );
    let _ = hub.stop(id).await.unwrap().wait().await;
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "stop failed".to_string(),
        }
    );
    assert_eq!(hub.snapshot().running, 1);

    let hold = backend.hold_next(Op::Stop);
    let stop = hub.stop(id).await.unwrap();
    hold.entered().await;
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Stop,
            detail: None,
        }
    );
    assert_eq!(hub.snapshot().running, 1);
    hold.release();
    stop.wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Stopped);
    assert_eq!(hub.snapshot().running, 0);
}
