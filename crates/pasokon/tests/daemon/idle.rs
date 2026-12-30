use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Clock, Operation, SpaceStatus};
use pasokon_core::{CallKind, CoreError, ErrorCode, Limits, Owner, Private};

use crate::support::{ManualClock, agent, create_desk, open, status, view};

fn idle_limits() -> Limits {
    Limits {
        max_running: 3,
        idle_suspend_minutes: 1,
        ..Limits::default()
    }
}

#[tokio::test]
async fn idle_pause_does_not_run_while_a_person_has_control_or_was_asked() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, idle_limits(), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    hub.take(id).await.unwrap();
    clock.set(180_000);
    hub.tick(clock.now()).await;
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);

    let other = create_desk(&hub, "Other").await;
    hub.hand_back(id, 2, None).unwrap();
    hub.request_human(other, agent("A"), Private::new("sign in"), 3_600_000)
        .unwrap();
    clock.set(240_000);
    hub.tick(clock.now()).await;
    assert_eq!(status(&hub, other), SpaceStatus::Running);
    assert_eq!(view(&hub, other).lease.owner, Owner::AgentRequestedHuman);
}

#[tokio::test]
async fn idle_pause_does_not_run_during_a_call() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, idle_limits(), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    clock.set(180_000);
    let started = Arc::new(AtomicBool::new(false));
    let call = {
        let hub = Arc::clone(&hub);
        let started = Arc::clone(&started);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Read, move |_ctx| {
                let started = Arc::clone(&started);
                async move {
                    started.store(true, Ordering::SeqCst);
                    std::future::pending::<Result<(), CoreError>>().await
                }
            })
            .await
        })
    };
    for _ in 0..100 {
        if started.load(Ordering::SeqCst) {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(started.load(Ordering::SeqCst));
    hub.tick(clock.now()).await;
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn idle_pause_does_not_run_during_an_operation() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, idle_limits(), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    clock.set(180_000);
    let stop = hub.stop(id).await.unwrap();
    hub.tick(clock.now()).await;
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Stop,
            detail: None,
        }
    );
    stop.wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Stopped);
}

#[tokio::test]
async fn idle_pause_marks_idle_pause_and_agent_call_resumes_it() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, idle_limits(), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    clock.set(180_000);
    hub.tick(clock.now()).await;
    for _ in 0..100 {
        if matches!(status(&hub, id), SpaceStatus::Paused { by_person: false }) {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: false });
    hub.run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
}

#[tokio::test]
async fn person_pause_is_not_resumed_by_an_agent_call() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, idle_limits(), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: true });
    let ran = Arc::new(AtomicBool::new(false));
    let ran_in_work = Arc::clone(&ran);
    let error = hub
        .run_call(id, agent("A"), CallKind::Read, move |_ctx| {
            let ran_in_work = Arc::clone(&ran_in_work);
            async move {
                ran_in_work.store(true, Ordering::SeqCst);
                Ok(())
            }
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);
    assert_eq!(error.message, "A person paused this desktop.");
    assert!(!ran.load(Ordering::SeqCst));
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: true });
}

#[tokio::test]
async fn take_while_pausing_ends_running() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, idle_limits(), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    clock.set(180_000);
    hub.tick(clock.now()).await;
    let taken = hub.take(id).await.unwrap();
    assert_eq!(taken.epoch, 2);
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
}
