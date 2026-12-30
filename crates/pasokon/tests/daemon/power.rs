use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, Operation, SpaceStatus};
use pasokon_core::{CoreError, ErrorCode, Guest, SpaceId};

use crate::support::{
    ManualClock, YieldingListBackend, create_desk, limits, open, open_with_backend, status,
};

#[tokio::test]
async fn two_creates_at_once_with_room_for_one() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(YieldingListBackend::new(fake));
    let hub = open_with_backend(backend, &dir, limits(1), clock).await;
    let first = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.create("One", Guest::Linux, None).await })
    };
    let second = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.create("Two", Guest::Linux, None).await })
    };
    let one = first.await.unwrap();
    let two = second.await.unwrap();
    let mut handles = Vec::new();
    let mut limit_reached = 0;
    for result in [one, two] {
        match result {
            Ok((_, handle)) => handles.push(handle),
            Err(error) => {
                assert_eq!(error.code, ErrorCode::SpaceLimitReached);
                limit_reached += 1;
            }
        }
    }
    assert_eq!(handles.len(), 1);
    assert_eq!(limit_reached, 1);
    for handle in handles {
        handle.wait().await.unwrap();
    }
    let snapshot = hub.snapshot();
    assert_eq!(snapshot.spaces.len(), 1);
    assert_eq!(snapshot.running, 1);
    assert_eq!(snapshot.max_running, 1);
}

async fn two_stopped(hub: &Arc<Hub>) -> (SpaceId, SpaceId) {
    let first = create_desk(hub, "One").await;
    hub.stop(first).await.unwrap().wait().await.unwrap();
    let second = create_desk(hub, "Two").await;
    hub.stop(second).await.unwrap().wait().await.unwrap();
    (first, second)
}

#[tokio::test]
async fn two_starts_at_once_with_limit_one() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(YieldingListBackend::new(fake));
    let hub = open_with_backend(backend, &dir, limits(1), clock).await;
    let (first, second) = two_stopped(&hub).await;
    let one = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            let handle = hub.start(first).await?;
            handle.wait().await
        })
    };
    let two = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            let handle = hub.start(second).await?;
            handle.wait().await
        })
    };
    let one = one.await.unwrap();
    let two = two.await.unwrap();
    assert_eq!(
        [
            one.as_ref().err().map(|e| e.code),
            two.as_ref().err().map(|e| e.code)
        ]
        .iter()
        .filter(|code| **code == Some(ErrorCode::SpaceLimitReached))
        .count(),
        1
    );
    assert_eq!([one, two].iter().filter(|result| result.is_ok()).count(), 1);
    let snapshot = hub.snapshot();
    assert_eq!(snapshot.running, 1);
    assert_eq!(snapshot.max_running, 1);
    assert_eq!(
        snapshot
            .spaces
            .iter()
            .filter(|view| view.status == SpaceStatus::Running)
            .count(),
        1
    );
}

#[tokio::test]
async fn failed_start_gives_its_place_back() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(1), clock).await;
    let (first, second) = two_stopped(&hub).await;
    fake.fail_next(
        Op::Start,
        CoreError::new(ErrorCode::BackendFailed, "start failed"),
    );
    let error = hub.start(first).await.unwrap().wait().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(
        status(&hub, first),
        SpaceStatus::Failed {
            message: "start failed".to_string(),
        }
    );
    hub.start(second).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, second), SpaceStatus::Running);
}

#[tokio::test]
async fn failed_create_gives_its_place_back() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(1), clock).await;
    fake.fail_next(
        Op::Create,
        CoreError::new(ErrorCode::BackendFailed, "create failed"),
    );
    let (first, handle) = hub.create("One", Guest::Linux, None).await.unwrap();
    assert!(handle.wait().await.is_err());
    let (second, handle) = hub.create("Two", Guest::Linux, None).await.unwrap();
    handle.wait().await.unwrap();
    assert_eq!(
        status(&hub, first),
        SpaceStatus::Failed {
            message: "create failed".to_string(),
        }
    );
    assert_eq!(status(&hub, second), SpaceStatus::Running);
}

#[tokio::test]
async fn cancelled_create_gives_its_place_back() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(1), clock).await;
    let guard = fake.hold_create();
    let (first, handle) = hub.create("One", Guest::Linux, None).await.unwrap();
    let Err(limit) = hub.create("Two", Guest::Linux, None).await else {
        panic!("second create must hit the limit");
    };
    assert_eq!(limit.code, ErrorCode::SpaceLimitReached);
    hub.cancel_create(first).await.unwrap();
    assert!(handle.wait().await.is_err());
    drop(guard);
    let (second, handle) = hub.create("Two", Guest::Linux, None).await.unwrap();
    handle.wait().await.unwrap();
    assert_eq!(status(&hub, second), SpaceStatus::Running);
    assert!(hub.snapshot().spaces.iter().all(|view| view.id != first));
}

#[tokio::test]
async fn finished_start_gives_its_place_back() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(1), clock).await;
    let (first, second) = two_stopped(&hub).await;
    hub.start(first).await.unwrap().wait().await.unwrap();
    hub.stop(first).await.unwrap().wait().await.unwrap();
    hub.start(second).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, second), SpaceStatus::Running);
}

#[tokio::test]
async fn second_operation_is_space_busy_and_failure_is_cleared_later() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let stop = hub.stop(id).await.unwrap();
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Stop,
            detail: None,
        }
    );
    let Err(busy) = hub.pause(id, true).await else {
        panic!("second operation must be busy");
    };
    assert_eq!(busy.code, ErrorCode::SpaceBusy);
    stop.wait().await.unwrap();
    fake.fail_next(
        Op::Start,
        CoreError::new(ErrorCode::BackendFailed, "start failed"),
    );
    let error = hub.start(id).await.unwrap().wait().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "start failed".to_string(),
        }
    );
    hub.start(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
}

#[tokio::test]
async fn start_clears_a_failure_on_a_running_desktop_without_calling_the_backend() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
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
    let before = fake
        .calls()
        .iter()
        .filter(|call| matches!(call, (op, _) if *op == Op::Start))
        .count();
    hub.start(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    let after = fake
        .calls()
        .iter()
        .filter(|call| matches!(call, (op, _) if *op == Op::Start))
        .count();
    assert_eq!(before, after);
}
