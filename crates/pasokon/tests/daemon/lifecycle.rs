use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CoreError, ErrorCode, Guest, Limits, Owner};

use crate::support::{
    ManualClock, TestBackend, create_desk, fail_disk, limits, open, open_with_backend,
    restore_disk, saved_state, status, view,
};

fn idle_limits() -> Limits {
    Limits {
        max_running: 3,
        idle_suspend_minutes: 1,
        ..Limits::default()
    }
}

async fn settle() {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
}

async fn wait_paused_idle(hub: &Arc<Hub>, id: pasokon_core::SpaceId) {
    for _ in 0..500 {
        if status(hub, id) == (SpaceStatus::Paused { by_person: false }) {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("space did not pause for idle");
}

#[tokio::test]
async fn successful_operations_update_last_active_at() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, idle_limits(), clock.clone()).await;
    let guard = fake.hold_create();
    let (id, handle) = hub.create("Desk", Guest::Linux, None).await.unwrap();
    clock.set(180_000);
    drop(guard);
    handle.wait().await.unwrap();
    assert_eq!(view(&hub, id).last_active_at, 180_000);
    clock.set(181_000);
    hub.tick(181_000).await;
    settle().await;
    assert_eq!(status(&hub, id), SpaceStatus::Running);

    for op in ["start", "restart", "reset"] {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(60_000));
        let fake = FakeBackend::new(8_192, 0);
        let hub = open(fake, &dir, idle_limits(), clock.clone()).await;
        let id = create_desk(&hub, "Desk").await;
        clock.set(180_000);
        hub.tick(180_000).await;
        wait_paused_idle(&hub, id).await;
        match op {
            "start" => hub.start(id).await.unwrap().wait().await.unwrap(),
            "restart" => hub.restart(id).await.unwrap().wait().await.unwrap(),
            _ => hub.reset(id).await.unwrap().wait().await.unwrap(),
        }
        assert_eq!(status(&hub, id), SpaceStatus::Running);
        assert_eq!(view(&hub, id).last_active_at, 180_000);
        clock.set(181_000);
        hub.tick(181_000).await;
        settle().await;
        assert_eq!(status(&hub, id), SpaceStatus::Running, "{op}");
    }

    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, idle_limits(), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    clock.set(90_000);
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    assert_eq!(view(&hub, id).last_active_at, 90_000);
}

#[tokio::test]
async fn paused_by_person_changes_only_when_the_desktop_changes() {
    for op in ["start", "stop", "restart", "reset"] {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(1_000));
        let fake = FakeBackend::new(8_192, 0);
        let hub = open(fake.clone(), &dir, limits(3), clock).await;
        let id = create_desk(&hub, "Desk").await;
        hub.pause(id, true).await.unwrap().wait().await.unwrap();
        let failed_op = match op {
            "start" => Op::Start,
            "stop" | "restart" => Op::Stop,
            _ => Op::Delete,
        };
        fake.fail_next(
            failed_op,
            CoreError::new(ErrorCode::BackendFailed, "op failed"),
        );
        let result = match op {
            "start" => hub.start(id).await.unwrap().wait().await,
            "stop" => hub.stop(id).await.unwrap().wait().await,
            "restart" => hub.restart(id).await.unwrap().wait().await,
            _ => hub.reset(id).await.unwrap().wait().await,
        };
        assert!(result.is_err(), "{op}");
        assert!(
            saved_state(&dir)
                .unwrap()
                .spaces
                .get(&id)
                .unwrap()
                .paused_by_person,
            "{op}"
        );
    }

    for op in ["start", "stop", "restart", "reset"] {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(1_000));
        let fake = FakeBackend::new(8_192, 0);
        let hub = open(fake, &dir, limits(3), clock).await;
        let id = create_desk(&hub, "Desk").await;
        hub.pause(id, true).await.unwrap().wait().await.unwrap();
        match op {
            "start" => hub.start(id).await.unwrap().wait().await.unwrap(),
            "stop" => hub.stop(id).await.unwrap().wait().await.unwrap(),
            "restart" => hub.restart(id).await.unwrap().wait().await.unwrap(),
            _ => hub.reset(id).await.unwrap().wait().await.unwrap(),
        }
        assert!(
            !saved_state(&dir)
                .unwrap()
                .spaces
                .get(&id)
                .unwrap()
                .paused_by_person,
            "{op}"
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let hold = backend.hold_next(Op::Pause);
    let pause = hub.pause(id, true).await.unwrap();
    hold.entered().await;
    assert!(
        saved_state(&dir)
            .unwrap()
            .spaces
            .get(&id)
            .unwrap()
            .paused_by_person
    );
    hold.release();
    pause.wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: true });
    assert_eq!(view(&hub, id).lease.owner, Owner::Agent);
}

#[tokio::test]
async fn paused_clear_save_failure_sets_dirty_but_operation_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    fail_disk(&dir);
    hub.start(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    restore_disk(&dir);
    clock.set(31_000);
    hub.tick(32_000).await;
    assert!(
        !saved_state(&dir)
            .unwrap()
            .spaces
            .get(&id)
            .unwrap()
            .paused_by_person
    );
}
