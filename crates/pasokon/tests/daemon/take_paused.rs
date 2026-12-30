use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Operation, SpaceStatus};
use pasokon_core::{ErrorCode, Owner};

use crate::support::{
    ManualClock, TestBackend, create_desk, limits, open_with_backend, saved_state, status, view,
};

async fn wait_running(hub: &Arc<pasokon::daemon::Hub>, id: pasokon_core::SpaceId) {
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if status(hub, id) == SpaceStatus::Running {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("space reaches running");
}

#[tokio::test]
async fn a_held_start_still_lets_take_answer_with_control() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    let start_hold = backend.hold_next(Op::Start);
    let taken = tokio::time::timeout(Duration::from_millis(500), hub.take(id))
        .await
        .expect("take answers while the start is held")
        .unwrap();
    assert!(taken.start_error.is_none());
    start_hold.entered().await;
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Start,
            detail: None,
        }
    );
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
    start_hold.release();
    wait_running(&hub, id).await;
}

#[tokio::test]
async fn a_refused_take_start_gives_control_and_the_gate_error() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open_with_backend(Arc::new(TestBackend::new(fake)), &dir, limits(1), clock).await;
    let first = create_desk(&hub, "First").await;
    hub.stop(first).await.unwrap().wait().await.unwrap();
    let paused = create_desk(&hub, "Paused").await;
    hub.pause(paused, true).await.unwrap().wait().await.unwrap();
    let _running = create_desk(&hub, "Running").await;
    let taken = hub.take(paused).await.unwrap();
    let error = taken.start_error.expect("start refusal is reported");
    assert_eq!(error.code, ErrorCode::SpaceLimitReached);
    assert_eq!(view(&hub, paused).lease.owner, Owner::Human);
    assert_eq!(
        status(&hub, paused),
        SpaceStatus::Paused { by_person: true }
    );
    assert!(
        saved_state(&dir)
            .unwrap()
            .spaces
            .get(&paused)
            .unwrap()
            .paused_by_person
    );
}

#[tokio::test]
async fn a_dropped_take_caller_still_gets_the_paused_desktop_started() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    let list_hold = backend.hold_next(Op::List);
    let caller = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.take(id).await })
    };
    list_hold.entered().await;
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    list_hold.release();
    wait_running(&hub, id).await;
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
}
