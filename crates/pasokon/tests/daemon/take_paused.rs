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

#[tokio::test]
async fn take_waits_for_gate_acceptance_of_a_pending_start_or_restart() {
    for op in ["start", "restart"] {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(1_000));
        let fake = FakeBackend::new(8_192, 0);
        let backend = Arc::new(TestBackend::new(fake));
        let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
        let id = create_desk(&hub, "Desk").await;
        hub.pause(id, false).await.unwrap().wait().await.unwrap();
        let list_hold = backend.hold_next(Op::List);
        let start_hold = backend.hold_next(Op::Start);
        let trigger = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                if op == "start" {
                    let handle = hub.start(id).await?;
                    handle.wait().await
                } else {
                    let handle = hub.restart(id).await?;
                    handle.wait().await
                }
            })
        };
        list_hold.entered().await;
        let take_task = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move { hub.take(id).await })
        };
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        assert!(!take_task.is_finished(), "{op}");
        list_hold.release();
        let taken = tokio::time::timeout(Duration::from_millis(500), take_task)
            .await
            .expect("take waits only for acceptance")
            .unwrap()
            .unwrap();
        assert!(taken.start_error.is_none(), "{op}");
        start_hold.entered().await;
        let expected_op = if op == "start" {
            Operation::Start
        } else {
            Operation::Restart
        };
        assert_eq!(
            status(&hub, id),
            SpaceStatus::Busy {
                op: expected_op,
                detail: None,
            },
            "{op}"
        );
        assert_eq!(view(&hub, id).lease.owner, Owner::Human, "{op}");
        start_hold.release();
        trigger.await.unwrap().unwrap();
        wait_running(&hub, id).await;
    }
}

#[tokio::test]
async fn take_starts_itself_when_a_pending_start_or_restart_is_refused() {
    for op in ["start", "restart"] {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(1_000));
        let fake = FakeBackend::new(8_192, 0);
        let backend = Arc::new(TestBackend::new(fake));
        let hub = open_with_backend(backend.clone(), &dir, limits(1), clock).await;
        let id = create_desk(&hub, "Desk").await;
        hub.pause(id, false).await.unwrap().wait().await.unwrap();
        let _other = create_desk(&hub, "Other").await;
        let list_hold = backend.hold_next(Op::List);
        let trigger = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                if op == "start" {
                    hub.run_call(
                        id,
                        pasokon_core::AgentRef {
                            id: "A".to_string(),
                            label: "Agent A".to_string(),
                        },
                        pasokon_core::CallKind::Read,
                        |_| async { Ok(()) },
                    )
                    .await
                    .map(|_| ())
                } else {
                    hub.restart(id).await.map(|_| ())
                }
            })
        };
        list_hold.entered().await;
        let take_task = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move { hub.take(id).await })
        };
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        assert!(!take_task.is_finished(), "{op}");
        list_hold.release();
        let taken = tokio::time::timeout(Duration::from_secs(1), take_task)
            .await
            .expect("take answers after refusal")
            .unwrap()
            .unwrap();
        let error = taken.start_error.expect("refused start reason");
        assert_eq!(error.code, ErrorCode::SpaceLimitReached, "{op}");
        assert_eq!(view(&hub, id).lease.owner, Owner::Human, "{op}");
        assert_eq!(
            status(&hub, id),
            SpaceStatus::Paused { by_person: false },
            "{op}"
        );
        trigger.abort();
        let _ = trigger.await;
    }
}
