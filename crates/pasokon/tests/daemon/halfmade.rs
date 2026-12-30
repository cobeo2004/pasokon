use std::sync::Arc;

use pasokon::backend::SpaceRuntime;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Operation, SpaceStatus};
use pasokon_core::{Guest, Limits, Power, Runtime, SpaceId};

use crate::support::{ManualClock, TestBackend, create_desk, limits, open_with_backend, status};

fn half_made(id: SpaceId, power: Power, memory_mb: u64) -> SpaceRuntime {
    SpaceRuntime {
        runtime: Runtime {
            runtime_id: format!("half-{id}"),
            name: id.container_name(),
            power,
            created_at: Some(1),
        },
        memory_mb,
    }
}

#[tokio::test]
async fn a_half_made_space_keeps_busy_status_and_is_never_an_orphan() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let create_hold = backend.hold_next(Op::Create);
    let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    create_hold.entered().await;
    backend.add_half_made(half_made(id, Power::Running, 2048));
    hub.refresh().await;
    let snapshot = hub.snapshot();
    assert!(snapshot.orphans.is_empty());
    assert_eq!(snapshot.spaces.len(), 1);
    assert_eq!(
        snapshot.spaces[0].status,
        SpaceStatus::Busy {
            op: Operation::Create,
            detail: None,
        }
    );
    backend.clear_half_made();
    create_hold.release();
    handle.wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);

    let running = create_desk(&hub, "Other").await;
    let stop_hold = backend.hold_next(Op::Stop);
    let stop = hub.stop(running).await.unwrap();
    stop_hold.entered().await;
    backend.add_half_made(half_made(running, Power::Stopped, 2048));
    hub.refresh().await;
    let snapshot = hub.snapshot();
    assert!(snapshot.orphans.is_empty());
    assert_eq!(
        status(&hub, running),
        SpaceStatus::Busy {
            op: Operation::Stop,
            detail: None,
        }
    );
    backend.clear_half_made();
    stop_hold.release();
    stop.wait().await.unwrap();
    assert_eq!(status(&hub, running), SpaceStatus::Stopped);
}

#[tokio::test]
async fn running_count_and_memory_count_a_space_once_when_reserved_and_listed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(5_000, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let existing = create_desk(&hub, "Existing").await;
    hub.stop(existing).await.unwrap().wait().await.unwrap();
    let tight = Limits {
        max_running: 2,
        memory_mb: 2048,
        ..Limits::default()
    };
    hub.set_limits(tight).unwrap();
    let create_hold = backend.hold_next(Op::Create);
    let (creating, create_handle) = hub.create("Creating", Guest::Linux, None).await.unwrap();
    create_hold.entered().await;
    backend.add_half_made(half_made(creating, Power::Running, 2048));
    hub.start(existing)
        .await
        .expect("gate counts the half-made space once")
        .wait()
        .await
        .unwrap();
    assert_eq!(status(&hub, existing), SpaceStatus::Running);
    assert_eq!(
        status(&hub, creating),
        SpaceStatus::Busy {
            op: Operation::Create,
            detail: None,
        }
    );
    backend.clear_half_made();
    create_hold.release();
    create_handle.wait().await.unwrap();
    let snapshot = hub.snapshot();
    assert_eq!(snapshot.running, 2);
    assert_eq!(snapshot.max_running, 2);
}

#[tokio::test]
async fn a_list_begun_before_an_operation_ends_cannot_overwrite_its_result() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let list_hold = backend.hold_next(Op::List);
    let refresh = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.refresh().await })
    };
    list_hold.entered().await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: true });
    list_hold.release();
    refresh.await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: true });
}

#[tokio::test]
async fn stale_refresh_does_not_turn_a_deleted_space_into_an_orphan() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let list_hold = backend.hold_next(Op::List);
    let refresh = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.refresh().await })
    };
    list_hold.entered().await;
    hub.delete(id).await.unwrap().wait().await.unwrap();
    list_hold.release();
    refresh.await.unwrap();
    let snapshot = hub.snapshot();
    assert!(snapshot.spaces.is_empty());
    assert!(snapshot.orphans.is_empty());
}
