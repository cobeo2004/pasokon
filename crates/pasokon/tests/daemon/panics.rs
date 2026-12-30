use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, Operation, SpaceStatus};
use pasokon_core::{ErrorCode, Guest};

use crate::support::{ManualClock, TestBackend, create_desk, limits, open_with_backend, status};

async fn wait_until<F>(hub: &Arc<Hub>, mut ready: F)
where
    F: FnMut(&Arc<Hub>) -> bool,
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
async fn dropping_the_create_caller_while_the_gate_waits_still_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let list_hold = backend.hold_next(Op::List);
    let caller = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.create("Desk", Guest::Linux, None).await })
    };
    list_hold.entered().await;
    caller.abort();
    match caller.await {
        Err(error) => assert!(error.is_cancelled()),
        Ok(_) => panic!("caller must be cancelled"),
    }
    list_hold.release();
    wait_until(&hub, |hub| {
        hub.snapshot()
            .spaces
            .first()
            .is_some_and(|view| view.status == SpaceStatus::Running)
    })
    .await;
    assert_eq!(hub.snapshot().spaces.len(), 1);
}

#[tokio::test]
async fn dropping_the_start_caller_while_the_gate_waits_undoes_busy() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.stop(id).await.unwrap().wait().await.unwrap();
    let list_hold = backend.hold_next(Op::List);
    let caller = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.start(id).await })
    };
    list_hold.entered().await;
    caller.abort();
    match caller.await {
        Err(error) => assert!(error.is_cancelled()),
        Ok(_) => panic!("caller must be cancelled"),
    }
    list_hold.release();
    wait_until(&hub, |hub| {
        hub.snapshot()
            .spaces
            .first()
            .is_some_and(|view| view.status == SpaceStatus::Running)
    })
    .await;
}

#[tokio::test]
async fn a_panicking_start_fails_the_operation_and_releases_the_gate() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(1), clock).await;
    let first = create_desk(&hub, "First").await;
    hub.stop(first).await.unwrap().wait().await.unwrap();
    let second = create_desk(&hub, "Second").await;
    hub.stop(second).await.unwrap().wait().await.unwrap();
    backend.panic_next(Op::Start);
    let error = hub.start(first).await.unwrap().wait().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The operation stopped unexpectedly.");
    assert_eq!(
        status(&hub, first),
        SpaceStatus::Failed {
            message: "The operation stopped unexpectedly.".to_string(),
        }
    );
    hub.start(second)
        .await
        .expect("gate place must be released")
        .wait()
        .await
        .unwrap();
    assert_eq!(status(&hub, second), SpaceStatus::Running);
}

#[tokio::test]
async fn a_panicking_create_fails_the_record_and_releases_the_gate() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(1), clock).await;
    backend.panic_next(Op::Create);
    let (id, handle) = hub
        .create("First", Guest::Linux, None)
        .await
        .expect("create reaches the backend");
    let error = handle.wait().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The operation stopped unexpectedly.");
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "The operation stopped unexpectedly.".to_string(),
        }
    );
    let (other, handle) = hub
        .create("Second", Guest::Linux, None)
        .await
        .expect("gate place must be released");
    handle.wait().await.unwrap();
    assert_eq!(status(&hub, other), SpaceStatus::Running);
}

#[tokio::test]
async fn late_panic_does_not_clear_a_newer_operation() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    backend.panic_list_after_next_create(Duration::from_millis(80));
    let (id, _handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    for _ in 0..500 {
        if status(&hub, id) == SpaceStatus::Running {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    let stop_hold = backend.hold_next(Op::Stop);
    let stop = hub.stop(id).await.unwrap();
    stop_hold.entered().await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Stop,
            detail: None,
        }
    );
    let Err(busy) = hub.pause(id, true).await else {
        panic!("pause must be refused while stop runs");
    };
    assert_eq!(busy.code, ErrorCode::SpaceBusy);
    stop_hold.release();
    stop.wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Stopped);
}
