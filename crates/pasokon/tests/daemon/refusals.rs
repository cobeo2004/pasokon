use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Operation, SpaceStatus};
use pasokon_core::{ErrorCode, Guest, Limits};

use crate::support::{
    ManualClock, TestBackend, create_desk, limits, open, open_with_backend, saved_state, status,
    view,
};

fn tight(max_running: u32, memory_mb: u64) -> Limits {
    Limits {
        max_running,
        memory_mb,
        ..Limits::default()
    }
}

#[tokio::test]
async fn refused_create_returns_the_gate_error_and_leaves_no_record() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, tight(1, 2048), clock.clone()).await;
    create_desk(&hub, "One").await;
    let Err(error) = hub.create("Two", Guest::Linux, None).await else {
        panic!("create must be refused by the limit");
    };
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);
    assert_eq!(hub.snapshot().spaces.len(), 1);
    assert_eq!(saved_state(&dir).unwrap().spaces.len(), 1);
    assert_eq!(
        fake.calls()
            .iter()
            .filter(|call| matches!(call, (op, _) if *op == Op::Create))
            .count(),
        1
    );

    let low_dir = tempfile::tempdir().unwrap();
    let low = FakeBackend::new(2_048, 0);
    let low_hub = open(low.clone(), &low_dir, tight(3, 2048), clock).await;
    let Err(memory) = low_hub.create("Low", Guest::Linux, None).await else {
        panic!("create must be refused for memory");
    };
    assert_eq!(memory.code, ErrorCode::NotEnoughMemory);
    assert!(low_hub.snapshot().spaces.is_empty());
    assert!(saved_state(&low_dir).is_none_or(|state| state.spaces.is_empty()));
    assert!(
        !low.calls()
            .iter()
            .any(|call| matches!(call, (op, _) if *op == Op::Create))
    );
}

#[tokio::test]
async fn refused_start_returns_the_gate_error_and_keeps_the_old_status() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, tight(1, 2048), clock.clone()).await;
    let first = create_desk(&hub, "First").await;
    hub.stop(first).await.unwrap().wait().await.unwrap();
    let second = create_desk(&hub, "Second").await;
    let Err(limit) = hub.start(first).await else {
        panic!("start must be refused by the limit");
    };
    assert_eq!(limit.code, ErrorCode::SpaceLimitReached);
    let view_now = view(&hub, first);
    assert_eq!(view_now.status, SpaceStatus::Stopped);
    assert!(view_now.lease.pen_holder.is_none());
    assert_eq!(status(&hub, second), SpaceStatus::Running);
    assert!(
        !saved_state(&dir)
            .unwrap()
            .spaces
            .get(&first)
            .unwrap()
            .paused_by_person
    );

    let low_dir = tempfile::tempdir().unwrap();
    let low = FakeBackend::new(3_000, 0);
    let low_hub = open(low, &low_dir, limits(3), clock).await;
    let stopped = create_desk(&low_hub, "Stopped").await;
    low_hub.stop(stopped).await.unwrap().wait().await.unwrap();
    create_desk(&low_hub, "Running").await;
    let Err(memory) = low_hub.start(stopped).await else {
        panic!("start must be refused for memory");
    };
    assert_eq!(memory.code, ErrorCode::NotEnoughMemory);
    assert_eq!(status(&low_hub, stopped), SpaceStatus::Stopped);
}

#[tokio::test]
async fn refused_start_of_a_person_paused_space_keeps_paused_by_person() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, tight(1, 2048), clock).await;
    let first = create_desk(&hub, "First").await;
    hub.stop(first).await.unwrap().wait().await.unwrap();
    let paused = create_desk(&hub, "Paused").await;
    hub.pause(paused, true).await.unwrap().wait().await.unwrap();
    let running = create_desk(&hub, "Running").await;
    let Err(error) = hub.start(paused).await else {
        panic!("start must be refused by the limit");
    };
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);
    let after = view(&hub, paused);
    assert_eq!(after.status, SpaceStatus::Paused { by_person: true });
    assert!(
        saved_state(&dir)
            .unwrap()
            .spaces
            .get(&paused)
            .unwrap()
            .paused_by_person
    );
    assert_eq!(status(&hub, running), SpaceStatus::Running);
}

#[tokio::test]
async fn create_and_start_wait_for_the_gate_and_return_already_busy() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let create_hold = backend.hold_next(Op::Create);
    let (id, create_handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Create,
            detail: None,
        }
    );
    create_hold.entered().await;
    let Err(busy) = hub.pause(id, true).await else {
        panic!("second operation must be refused while create is busy");
    };
    assert_eq!(busy.code, ErrorCode::SpaceBusy);
    create_hold.release();
    create_handle.wait().await.unwrap();
    hub.stop(id).await.unwrap().wait().await.unwrap();

    let start_hold = backend.hold_next(Op::Start);
    let start_handle = hub.start(id).await.unwrap();
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Start,
            detail: None,
        }
    );
    start_hold.entered().await;
    let Err(busy) = hub.stop(id).await else {
        panic!("second operation must be refused while start is busy");
    };
    assert_eq!(busy.code, ErrorCode::SpaceBusy);
    start_hold.release();
    start_handle.wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
}

#[tokio::test]
async fn second_operation_during_the_gate_wait_is_space_busy() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.stop(id).await.unwrap().wait().await.unwrap();
    let list_hold = backend.hold_next(Op::List);
    let start = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.start(id).await })
    };
    list_hold.entered().await;
    let Err(busy) = hub.pause(id, true).await else {
        panic!("operation during gate wait must be busy");
    };
    assert_eq!(busy.code, ErrorCode::SpaceBusy);
    list_hold.release();
    let handle = start.await.unwrap().unwrap();
    handle.wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
}

#[tokio::test]
async fn restart_and_reset_gate_refusal_becomes_failed_with_gate_message() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, tight(1, 2048), clock).await;
    let first = create_desk(&hub, "First").await;
    hub.stop(first).await.unwrap().wait().await.unwrap();
    create_desk(&hub, "Second").await;
    let gate_message = "At most 1 spaces can run at once.".to_string();

    let restart_error = hub.restart(first).await.unwrap().wait().await.unwrap_err();
    assert_eq!(restart_error.code, ErrorCode::SpaceLimitReached);
    assert_eq!(
        status(&hub, first),
        SpaceStatus::Failed {
            message: gate_message.clone(),
        }
    );

    let reset_error = hub.reset(first).await.unwrap().wait().await.unwrap_err();
    assert_eq!(reset_error.code, ErrorCode::SpaceLimitReached);
    assert_eq!(
        status(&hub, first),
        SpaceStatus::Failed {
            message: gate_message,
        }
    );
    assert!(hub.snapshot().spaces.iter().any(|view| view.id == first));
}

#[tokio::test]
async fn start_on_a_running_space_is_ok_and_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let before = hub.snapshot();
    hub.start(id).await.unwrap().wait().await.unwrap();
    let after = hub.snapshot();
    assert_eq!(after.spaces[0].status, SpaceStatus::Running);
    assert_eq!(after.spaces[0].lease, before.spaces[0].lease);
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| matches!(call, (op, _) if *op == Op::Start))
    );
}

#[tokio::test]
async fn set_limits_validates_and_applies_from_the_next_check() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    assert_eq!(hub.snapshot().max_running, 3);
    let invalid = Limits {
        max_running: 0,
        ..Limits::default()
    };
    let error = hub.set_limits(invalid).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(hub.snapshot().max_running, 3);

    hub.set_limits(tight(1, 2048)).unwrap();
    assert_eq!(hub.snapshot().max_running, 1);
    let first = create_desk(&hub, "One").await;
    let Err(limit) = hub.create("Two", Guest::Linux, None).await else {
        panic!("new limit must refuse the second create");
    };
    assert_eq!(limit.code, ErrorCode::SpaceLimitReached);
    assert_eq!(status(&hub, first), SpaceStatus::Running);

    hub.set_limits(tight(2, 1024)).unwrap();
    let second = create_desk(&hub, "Two").await;
    assert_eq!(status(&hub, second), SpaceStatus::Running);
    assert_eq!(view(&hub, second).memory_mb, 1024);
    assert_eq!(hub.snapshot().max_running, 2);
}

#[tokio::test]
async fn accepted_start_clears_paused_by_person() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    assert!(
        saved_state(&dir)
            .unwrap()
            .spaces
            .get(&id)
            .unwrap()
            .paused_by_person
    );
    hub.start(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    assert!(
        !saved_state(&dir)
            .unwrap()
            .spaces
            .get(&id)
            .unwrap()
            .paused_by_person
    );
}
