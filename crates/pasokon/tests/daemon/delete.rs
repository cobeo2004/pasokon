use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CoreError, ErrorCode};

use crate::support::{
    ManualClock, binding, create_bound, create_desk, limits, open, saved_state, status, store, view,
};

#[tokio::test]
async fn delete_with_missing_container_removes_record() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    let reopened = Hub::open(
        Arc::new(FakeBackend::new(8_192, 0)),
        store(&dir),
        limits(3),
        clock,
    )
    .await
    .unwrap();
    assert_eq!(
        status(&reopened, id),
        SpaceStatus::Failed {
            message: "This desktop is missing. Reset or delete it.".to_string(),
        }
    );
    reopened.delete(id).await.unwrap().wait().await.unwrap();
    assert!(reopened.snapshot().spaces.is_empty());
    assert!(saved_state(&dir).unwrap().spaces.is_empty());
}

#[tokio::test]
async fn delete_that_fails_keeps_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fake.fail_next(
        Op::Delete,
        CoreError::new(ErrorCode::BackendFailed, "delete failed"),
    );
    let error = hub.delete(id).await.unwrap().wait().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "delete failed".to_string(),
        }
    );
    assert!(saved_state(&dir).unwrap().spaces.contains_key(&id));
    hub.delete(id).await.unwrap().wait().await.unwrap();
    assert!(hub.snapshot().spaces.is_empty());
}

#[tokio::test]
async fn reset_recreates_the_same_record_and_keeps_the_lease() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_bound(&hub, "Desk", binding("ws-1", "Workspace", "/work/one")).await;
    let taken = hub.take(id).await.unwrap();
    assert_eq!(taken.epoch, 2);
    hub.reset(id).await.unwrap().wait().await.unwrap();
    let view = view(&hub, id);
    assert_eq!(view.status, SpaceStatus::Running);
    assert_eq!(view.name, "Desk");
    assert_eq!(view.lease.owner, pasokon_core::Owner::Human);
    assert_eq!(view.lease.epoch, taken.epoch);
    assert_eq!(
        view.binding.as_ref().map(|binding| binding.path.as_str()),
        Some("/work/one")
    );
}

#[tokio::test]
async fn reset_recreates_a_missing_container() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    let reopened = Hub::open(
        Arc::new(FakeBackend::new(8_192, 0)),
        store(&dir),
        limits(3),
        clock,
    )
    .await
    .unwrap();
    assert!(matches!(status(&reopened, id), SpaceStatus::Failed { .. }));
    reopened.reset(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&reopened, id), SpaceStatus::Running);
}
