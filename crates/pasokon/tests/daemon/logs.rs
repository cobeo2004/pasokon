use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::SpaceLogs;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::Store;
use pasokon_core::{Backend, CoreError, ErrorCode, Guest, Lease, SpaceId, SpaceRecord, State};

use crate::support::{
    ManualClock, TestBackend, create_desk, limits, open, open_with_backend, view,
};

fn record(id: SpaceId) -> SpaceRecord {
    SpaceRecord {
        id,
        name: "Saved".to_string(),
        backend: Backend::Docker,
        guest: Guest::Linux,
        paused_by_person: false,
        binding: None,
        removed_workspace: None,
        lease: Lease::new(0),
        created_at: 0,
        last_active_at: 0,
        remote_address: None,
        synced: None,
    }
}

#[tokio::test]
async fn an_unknown_space_is_space_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let absent = SpaceId::from_bytes([99u8; 8]);
    let error = hub.logs(absent).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
    assert_eq!(error.message, "Space not found.");
    assert!(!fake.calls().iter().any(|(op, _)| *op == Op::Logs));
}

#[tokio::test]
async fn a_saved_space_without_a_container_answers_empty() {
    let dir = tempfile::tempdir().unwrap();
    let id = SpaceId::from_bytes([9u8; 8]);
    let mut state = State::new();
    state.add(record(id)).unwrap();
    Store::new(dir.path().join("state.json"))
        .save(&state)
        .unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open_with_backend(Arc::new(fake.clone()), &dir, limits(3), clock).await;
    assert_eq!(hub.logs(id).await.unwrap(), SpaceLogs::default());
    assert!(fake.calls().iter().any(|(op, _)| *op == Op::Logs));
}

#[tokio::test]
async fn a_backend_failure_passes_through() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fake.fail_next(
        Op::Logs,
        CoreError::new(ErrorCode::BackendFailed, "The operation timed out."),
    );
    let error = hub.logs(id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The operation timed out.");
}

#[tokio::test]
async fn a_held_create_does_not_block_logs() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let desk = create_desk(&hub, "Desk").await;
    fake.set_logs(
        desk,
        SpaceLogs {
            lines: vec!["from the fake".to_string()],
            truncated: false,
        },
    );

    let hold = backend.hold_next(Op::Create);
    let create_hub = Arc::clone(&hub);
    let task = tokio::spawn(async move { create_hub.create("Held", Guest::Linux, None).await });
    tokio::time::timeout(Duration::from_secs(2), hold.entered())
        .await
        .expect("create reached the backend");

    let logs = tokio::time::timeout(Duration::from_millis(500), hub.logs(desk))
        .await
        .expect("logs are not blocked by the create")
        .expect("logs answer");
    assert_eq!(logs.lines, vec!["from the fake".to_string()]);

    hold.release();
    let (_, handle) = task.await.unwrap().expect("create starts");
    handle.wait().await.expect("create finishes");
}

#[tokio::test]
async fn logs_change_no_snapshot_time_or_counter() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    fake.set_logs(
        id,
        SpaceLogs {
            lines: vec!["quiet".to_string()],
            truncated: false,
        },
    );
    clock.advance(5_000);
    let before_snapshot = hub.snapshot();
    let before_last = view(&hub, id).last_active_at;
    let before_version = hub.version();

    let found = hub.logs(id).await.unwrap();
    assert_eq!(found.lines, vec!["quiet".to_string()]);
    assert_eq!(hub.snapshot(), before_snapshot);
    assert_eq!(view(&hub, id).last_active_at, before_last);
    assert_eq!(hub.version(), before_version);
}

#[tokio::test]
async fn logs_work_while_a_person_has_control() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fake.set_logs(
        id,
        SpaceLogs {
            lines: vec!["person reads logs".to_string()],
            truncated: false,
        },
    );
    hub.take(id).await.unwrap();
    let found = hub.logs(id).await.unwrap();
    assert_eq!(found.lines, vec!["person reads logs".to_string()]);
}

#[tokio::test]
async fn a_closing_hub_refuses_logs() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.close(Duration::from_secs(1)).await;
    let error = hub.logs(id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::DaemonNotRunning);
    assert_eq!(error.message, "pasokon is closing.");
}
