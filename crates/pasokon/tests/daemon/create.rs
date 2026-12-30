use std::sync::Arc;

use pasokon::backend::fake::{Call, FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CoreError, ErrorCode, Guest};

use crate::support::{
    ManualClock, binding, create_bound, create_desk, limits, open, saved_state, status, store, view,
};

#[tokio::test]
async fn create_saves_record_before_container_starts() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock.clone()).await;
    let guard = fake.hold_create();
    let (id, handle) = hub
        .create("Desk", Guest::Linux, None)
        .await
        .expect("create starts");
    let saved = saved_state(&dir).unwrap();
    assert!(saved.spaces.contains_key(&id));

    let second = Hub::open(
        Arc::new(FakeBackend::new(8_192, 0)),
        store(&dir),
        limits(3),
        clock.clone(),
    )
    .await
    .unwrap();
    let loaded = view(&second, id);
    assert_eq!(
        loaded.status,
        SpaceStatus::Failed {
            message: "This desktop is missing. Reset or delete it.".to_string(),
        }
    );

    drop(guard);
    handle.wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    assert!(
        fake.calls()
            .iter()
            .any(|call| matches!(call, Call::Create(space) if *space == id))
    );
}

#[tokio::test]
async fn create_container_failure_keeps_record_for_reset() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    fake.fail_next(
        Op::Create,
        CoreError::new(ErrorCode::BackendFailed, "The container failed."),
    );
    let (id, handle) = hub
        .create("Desk", Guest::Linux, None)
        .await
        .expect("create starts");
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The container failed.");
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "The container failed.".to_string(),
        }
    );
    assert!(saved_state(&dir).unwrap().spaces.contains_key(&id));

    hub.reset(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
}

#[tokio::test]
async fn cancel_create_removes_record_once_the_create_ends() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let guard = fake.hold_create();
    let (id, handle) = hub
        .create("Desk", Guest::Linux, None)
        .await
        .expect("create starts");
    let mut entered = false;
    for _ in 0..100 {
        if fake
            .calls()
            .iter()
            .any(|call| matches!(call, Call::Create(space) if *space == id))
        {
            entered = true;
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(entered);

    hub.cancel_create(id).await.unwrap();
    assert!(hub.snapshot().spaces.is_empty());
    assert!(!saved_state(&dir).unwrap().spaces.contains_key(&id));
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The create was cancelled.");
    drop(guard);
}

#[tokio::test]
async fn cancel_create_before_the_backend_starts_removes_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let (id, handle) = hub
        .create("Desk", Guest::Linux, None)
        .await
        .expect("create starts");
    hub.cancel_create(id).await.unwrap();
    assert!(hub.snapshot().spaces.is_empty());
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
}

#[tokio::test]
async fn create_validates_name_and_workspace_before_saving() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let first = create_bound(&hub, "One", binding("ws-1", "Workspace", "/work/one")).await;
    assert_eq!(hub.snapshot().spaces.len(), 1);

    let Err(duplicate) = hub
        .create(
            "Two",
            Guest::Linux,
            Some(binding("ws-1", "Workspace", "/work/one")),
        )
        .await
    else {
        panic!("duplicate workspace must fail");
    };
    assert_eq!(duplicate.code, ErrorCode::InvalidInput);

    let Err(empty_name) = hub.create("   ", Guest::Linux, None).await else {
        panic!("empty name must fail");
    };
    assert_eq!(empty_name.code, ErrorCode::InvalidInput);
    assert_eq!(hub.snapshot().spaces.len(), 1);
    assert_eq!(saved_state(&dir).unwrap().spaces.len(), 1);
    assert_eq!(view(&hub, first).name, "One");
    assert_eq!(
        fake.calls()
            .iter()
            .filter(|call| matches!(call, Call::Create(_)))
            .count(),
        1
    );
}

#[tokio::test]
async fn create_generates_a_fresh_id_and_saves_the_trimmed_name() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let first = create_desk(&hub, "  Desk one  ").await;
    let second = create_desk(&hub, "Desk two").await;
    assert_ne!(first, second);
    assert_eq!(first.to_string().len(), 16);
    assert_eq!(view(&hub, first).name, "Desk one");
    let saved = saved_state(&dir).unwrap();
    assert_eq!(saved.spaces.get(&first).unwrap().name, "Desk one");
}
