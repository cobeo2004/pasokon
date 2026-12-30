use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CallKind, ErrorCode, Limits, Owner, SpaceId};

use crate::support::{
    ManualClock, TestBackend, agent, create_desk, open_with_backend, status, view,
};

fn call_limits() -> Limits {
    Limits {
        max_running: 3,
        human_wait_s: 60,
        ..Limits::default()
    }
}

async fn idle_paused_desk(hub: &Arc<Hub>) -> SpaceId {
    let id = create_desk(hub, "Desk").await;
    hub.pause(id, false).await.unwrap().wait().await.unwrap();
    assert_eq!(status(hub, id), SpaceStatus::Paused { by_person: false });
    id
}

#[tokio::test(start_paused = true)]
async fn call_waiting_for_start_gate_waits_out_person_control() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, call_limits(), clock).await;
    let id = idle_paused_desk(&hub).await;
    let list_hold = backend.hold_next(Op::List);
    let call = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
                .await
        })
    };
    list_hold.entered().await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    let take = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.take(id).await })
    };
    let epoch = loop {
        let lease = view(&hub, id).lease;
        if lease.owner == Owner::Human {
            break lease.epoch;
        }
        tokio::task::yield_now().await;
    };
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!call.is_finished(), "call ended while person had control");
    }
    hub.hand_back(id, epoch, None).unwrap();
    tokio::task::yield_now().await;
    assert!(!call.is_finished(), "call ended right after hand back");
    list_hold.release();
    let outcome = tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("call ends after list release")
        .unwrap();
    assert!(outcome.is_ok());
    let _ = take.await;
}

#[tokio::test(start_paused = true)]
async fn call_start_gate_wait_and_start_wait_share_one_30s_limit() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, call_limits(), clock).await;
    let id = idle_paused_desk(&hub).await;
    let list_hold = backend.hold_next(Op::List);
    let start_hold = backend.hold_next(Op::Start);
    let started = tokio::time::Instant::now();
    let call = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
                .await
        })
    };
    list_hold.entered().await;
    tokio::time::sleep(Duration::from_secs(20)).await;
    list_hold.release();
    let outcome = tokio::time::timeout(Duration::from_secs(15), call)
        .await
        .expect("call returns at the 30 second limit")
        .unwrap();
    assert_eq!(outcome.unwrap_err().code, ErrorCode::SpaceBusy);
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_secs(30) && elapsed <= Duration::from_millis(30_500),
        "{elapsed:?}"
    );
    start_hold.release();
    for _ in 0..500 {
        if status(&hub, id) == SpaceStatus::Running {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("start did not continue in the background");
}
