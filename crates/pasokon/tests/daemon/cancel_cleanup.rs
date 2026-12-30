use std::sync::Arc;

use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::SpaceStatus;
use pasokon_core::{CoreError, ErrorCode, Guest};

use crate::support::{
    ManualClock, TestBackend, fail_disk, limits, open_with_backend, restore_disk, saved_state,
    status,
};

#[tokio::test]
async fn cancelled_create_always_deletes_whatever_the_create_answered() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    backend.leak_next_create_error(CoreError::new(
        ErrorCode::BackendFailed,
        "The create was cancelled.",
    ));
    let create_hold = backend.hold_next(Op::Create);
    let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    create_hold.entered().await;
    let cancel_hold = backend.hold_next(Op::CancelCreate);
    let cancel = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.cancel_create(id).await })
    };
    cancel_hold.entered().await;
    cancel_hold.release();
    create_hold.release();
    cancel.await.unwrap().unwrap();
    assert!(fake.list().await.unwrap().is_empty());
    let snapshot = hub.snapshot();
    assert!(snapshot.spaces.is_empty());
    assert!(snapshot.orphans.is_empty());
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.message, "The create was cancelled.");
}

#[tokio::test]
async fn cancel_cleanup_delete_failure_is_returned_by_cancel_and_delete() {
    for op in ["cancel", "delete"] {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(1_000));
        let fake = FakeBackend::new(8_192, 0);
        let backend = Arc::new(TestBackend::new(fake.clone()));
        let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
        backend.leak_next_create_error(CoreError::new(
            ErrorCode::BackendFailed,
            "The create was cancelled.",
        ));
        let create_hold = backend.hold_next(Op::Create);
        let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
        create_hold.entered().await;
        let cancel_hold = backend.hold_next(Op::CancelCreate);
        let task = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                if op == "cancel" {
                    hub.cancel_create(id).await.map(|_| ())
                } else {
                    hub.delete(id).await.map(|_| ())
                }
            })
        };
        cancel_hold.entered().await;
        fake.fail_next(
            Op::Delete,
            CoreError::new(ErrorCode::BackendFailed, "disable failed"),
        );
        cancel_hold.release();
        create_hold.release();
        let error = task.await.unwrap().unwrap_err();
        assert_eq!(error.message, "disable failed");
        assert_eq!(
            status(&hub, id),
            SpaceStatus::Failed {
                message: "disable failed".to_string(),
            }
        );
        assert!(saved_state(&dir).unwrap().spaces.contains_key(&id));
        let error = handle.wait().await.unwrap_err();
        assert_eq!(error.message, "disable failed");
    }
}

#[tokio::test]
async fn cancel_cleanup_save_failure_keeps_record_and_returns_error() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    backend.leak_next_create_error(CoreError::new(
        ErrorCode::BackendFailed,
        "The create was cancelled.",
    ));
    let create_hold = backend.hold_next(Op::Create);
    let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    create_hold.entered().await;
    let cancel_hold = backend.hold_next(Op::CancelCreate);
    let cancel = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.cancel_create(id).await })
    };
    cancel_hold.entered().await;
    fail_disk(&dir);
    cancel_hold.release();
    create_hold.release();
    let error = cancel.await.unwrap().unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The change could not be saved.");
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "The change could not be saved.".to_string(),
        }
    );
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.message, "The change could not be saved.");
    restore_disk(&dir);
}
