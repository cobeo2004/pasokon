use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CoreError, ErrorCode, Limits, Power, SpaceId};

use crate::support::{
    ManualClock, TestBackend, create_desk, limits, open, open_with_backend, record_runtime,
    state_path, status, store, view,
};

#[tokio::test]
async fn open_shows_state_saved_without_a_container_as_failed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Saved desk").await;
    drop(hub);
    let reopened = Hub::open(
        Arc::new(FakeBackend::new(8_192, 0)),
        store(&dir),
        limits(3),
        clock,
    )
    .await
    .unwrap();
    let snapshot = reopened.snapshot();
    assert_eq!(snapshot.spaces.len(), 1);
    assert_eq!(snapshot.spaces[0].id, id);
    assert_eq!(
        snapshot.spaces[0].status,
        SpaceStatus::Failed {
            message: "This desktop is missing. Reset or delete it.".to_string(),
        }
    );
    assert_eq!(snapshot.running, 0);
}

#[tokio::test]
async fn open_reports_a_container_without_a_record_as_an_orphan() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let space = SpaceId::from_bytes(42u64.to_be_bytes());
    record_runtime(&fake, space, Power::Running);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let snapshot = hub.snapshot();
    assert!(snapshot.spaces.is_empty());
    assert_eq!(snapshot.orphans.len(), 1);
    assert_eq!(snapshot.orphans[0].name, space.container_name());
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| matches!(call, (op, _) if *op == Op::Delete))
    );
}

#[tokio::test]
async fn list_failure_at_open_still_opens_and_keeps_last_status_on_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    fake.fail_next(
        Op::List,
        CoreError::new(ErrorCode::BackendFailed, "docker unavailable"),
    );
    hub.refresh().await;
    let snapshot = hub.snapshot();
    assert_eq!(
        snapshot.backend_error.as_deref(),
        Some("docker unavailable")
    );
    assert_eq!(status(&hub, id), SpaceStatus::Running);

    let failing = FakeBackend::new(8_192, 0);
    failing.fail_next(
        Op::List,
        CoreError::new(ErrorCode::BackendFailed, "still unavailable"),
    );
    let reopened = Hub::open(Arc::new(failing), store(&dir), limits(3), clock)
        .await
        .unwrap();
    let snapshot = reopened.snapshot();
    assert_eq!(snapshot.backend_error.as_deref(), Some("still unavailable"));
    assert_eq!(snapshot.spaces.len(), 1);
}

#[tokio::test]
async fn open_sets_a_broken_state_file_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = state_path(&dir);
    std::fs::write(&path, b"not-json").unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = Hub::open(Arc::new(fake), store(&dir), limits(3), clock)
        .await
        .unwrap();
    let snapshot = hub.snapshot();
    assert!(snapshot.state_set_aside);
    assert!(snapshot.spaces.is_empty());
    assert!(!path.exists());
    let broken = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("state.broken-")
        })
        .expect("broken file set aside");
    assert_eq!(std::fs::read(broken.path()).unwrap(), b"not-json");
}

#[tokio::test]
async fn open_before_the_first_list_reports_docker_could_not_be_checked() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let id = {
        let hub = open(fake.clone(), &dir, limits(3), clock.clone()).await;
        create_desk(&hub, "Desk").await
    };
    fake.fail_next(Op::List, CoreError::new(ErrorCode::BackendFailed, "BOOM"));
    let hub = open(fake, &dir, limits(3), clock).await;
    assert_eq!(
        view(&hub, id).status,
        SpaceStatus::Failed {
            message: "Docker could not be checked yet.".to_string(),
        }
    );
    assert_eq!(hub.snapshot().backend_error.as_deref(), Some("BOOM"));
}

#[tokio::test]
async fn timer_refresh_panic_clears_refresh_running() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    let before = backend.list_attempts();
    backend.panic_next(Op::List);
    clock.set(20_000);
    hub.tick(20_000).await;
    for _ in 0..300 {
        if backend.list_attempts() > before {
            break;
        }
        tokio::task::yield_now().await;
    }
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    clock.set(40_000);
    hub.tick(40_000).await;
    for _ in 0..300 {
        if backend.list_attempts() > before + 1 {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(backend.list_attempts() >= before + 2);
    assert_eq!(status(&hub, id), SpaceStatus::Running);
}

#[tokio::test]
async fn open_refuses_limits_that_validate_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let invalid = Limits {
        memory_mb: 0,
        idle_suspend_minutes: 0,
        ..limits(3)
    };
    let result = Hub::open(
        Arc::new(FakeBackend::new(8_192, 0)),
        store(&dir),
        invalid,
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    let Err(error) = result else {
        panic!("invalid limits must be refused");
    };
    assert_eq!(error.code, ErrorCode::InvalidInput);
}
