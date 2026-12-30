use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CoreError, ErrorCode, Guest};

use crate::support::{ManualClock, TestBackend, limits, open_with_backend, saved_state, status};

async fn wait_until<F>(hub: &Arc<Hub>, mut ready: F)
where
    F: FnMut(&Hub) -> bool,
{
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if ready(hub) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("condition reached");
}

#[tokio::test]
async fn delete_on_a_creating_space_does_the_same_as_cancel_create() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open_with_backend(
        Arc::new(TestBackend::new(fake.clone())),
        &dir,
        limits(3),
        clock,
    )
    .await;
    let guard = fake.hold_create();
    let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    let mut entered = false;
    for _ in 0..200 {
        if fake
            .calls()
            .iter()
            .any(|call| matches!(call, (op, space) if *op == Op::Create && *space == Some(id)))
        {
            entered = true;
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(entered);
    hub.delete(id).await.unwrap().wait().await.unwrap();
    assert!(hub.snapshot().spaces.is_empty());
    assert!(!saved_state(&dir).unwrap().spaces.contains_key(&id));
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.message, "The create was cancelled.");
    drop(guard);
}

#[tokio::test]
async fn a_failed_cancel_cleanup_delete_keeps_the_record_failed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let create_hold = backend.hold_next(Op::Create);
    let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    create_hold.entered().await;
    let cancel_hold = backend.hold_next(Op::CancelCreate);
    let cancel = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.cancel_create(id).await })
    };
    cancel_hold.entered().await;
    fake.fail_next(
        Op::Delete,
        CoreError::new(ErrorCode::BackendFailed, "delete failed"),
    );
    cancel_hold.release();
    create_hold.release();
    let cancel_error = cancel.await.unwrap().unwrap_err();
    assert_eq!(cancel_error.message, "delete failed");
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.message, "delete failed");
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "delete failed".to_string(),
        }
    );
    assert!(saved_state(&dir).unwrap().spaces.contains_key(&id));
}

#[tokio::test]
async fn cancel_cleanup_runs_after_the_cancel_caller_goes_away() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let create_hold = backend.hold_next(Op::Create);
    let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    create_hold.entered().await;
    let cancel_hold = backend.hold_next(Op::CancelCreate);
    let cancel = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.cancel_create(id).await })
    };
    cancel_hold.entered().await;
    cancel.abort();
    assert!(cancel.await.unwrap_err().is_cancelled());
    cancel_hold.release();
    create_hold.release();
    wait_until(&hub, |hub| hub.snapshot().spaces.is_empty()).await;
    assert!(!saved_state(&dir).unwrap().spaces.contains_key(&id));
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.message, "The create was cancelled.");
    assert!(
        fake.calls()
            .iter()
            .any(|call| matches!(call, (op, space) if *op == Op::Delete && *space == Some(id)))
    );
}

#[tokio::test(start_paused = true)]
async fn cancel_create_retries_when_the_first_cancel_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let guard = fake.hold_create();
    let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    for _ in 0..200 {
        if fake
            .list()
            .await
            .unwrap()
            .iter()
            .any(|space| space.runtime.name == id.container_name())
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    backend.ignore_next_cancels(1);
    tokio::time::timeout(Duration::from_secs(2), hub.cancel_create(id))
        .await
        .expect("cancel returns")
        .unwrap();
    assert!(backend.cancel_attempts() >= 2);
    assert!(hub.snapshot().spaces.is_empty());
    assert!(!saved_state(&dir).unwrap().spaces.contains_key(&id));
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.message, "The create was cancelled.");
    drop(guard);
}
