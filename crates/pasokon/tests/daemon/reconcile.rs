use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CoreError, ErrorCode, Power, SpaceId};

use crate::support::{
    ManualClock, create_desk, limits, open, record_runtime, state_path, status, store,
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
