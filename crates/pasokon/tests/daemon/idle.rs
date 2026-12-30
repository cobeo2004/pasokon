use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Clock, Operation, SpaceStatus};
use pasokon_core::{CallKind, CoreError, ErrorCode, Limits, Owner, Private};

use crate::support::{
    ManualClock, TestBackend, agent, create_desk, limits, open, open_with_backend, status, view,
};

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
    assert!(taken.start_error.is_none());
    for _ in 0..200 {
        if status(&hub, id) == SpaceStatus::Running {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
}

#[tokio::test]
async fn a_refused_idle_start_returns_its_error_and_is_tried_once() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, false).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: false });
    backend.refuse_starts(CoreError::new(ErrorCode::BackendFailed, "start refused"));
    let ran = Arc::new(AtomicBool::new(false));
    let ran_in_work = Arc::clone(&ran);
    let outcome = tokio::time::timeout(
        Duration::from_secs(2),
        hub.run_call(id, agent("A"), CallKind::Read, move |_ctx| {
            let ran_in_work = Arc::clone(&ran_in_work);
            async move {
                ran_in_work.store(true, Ordering::SeqCst);
                Ok(())
            }
        }),
    )
    .await
    .expect("call returns after the failed start");
    let error = outcome.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "start refused");
    assert!(!ran.load(Ordering::SeqCst));
    assert_eq!(backend.start_attempts(), 1);
}

#[tokio::test(start_paused = true)]
async fn agent_call_start_gate_wait_counts_toward_the_30s_limit() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, false).await.unwrap().wait().await.unwrap();
    let list_hold = backend.hold_next(Op::List);
    let call = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
                .await
        })
    };
    list_hold.entered().await;
    let outcome = tokio::time::timeout(Duration::from_secs(60), call)
        .await
        .expect("call returns after 30 seconds")
        .unwrap();
    assert_eq!(outcome.unwrap_err().code, ErrorCode::SpaceBusy);
    list_hold.release();
    for _ in 0..500 {
        if status(&hub, id) == SpaceStatus::Running {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("start did not continue in the background");
}

#[tokio::test(start_paused = true)]
async fn agent_call_30s_limit_is_set_once_and_not_reset_by_another_wait() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let pause_hold = backend.hold_next(Op::Pause);
    let pause = hub.pause(id, false).await.unwrap();
    pause_hold.entered().await;
    let start_hold = backend.hold_next(Op::Start);
    let started = tokio::time::Instant::now();
    let call = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
                .await
        })
    };
    tokio::time::sleep(Duration::from_secs(20)).await;
    pause_hold.release();
    pause.wait().await.unwrap();
    start_hold.entered().await;
    let outcome = tokio::time::timeout(Duration::from_secs(15), call)
        .await
        .expect("call returns at the 30 second limit")
        .unwrap();
    assert_eq!(outcome.unwrap_err().code, ErrorCode::SpaceBusy);
    assert_eq!(started.elapsed(), Duration::from_secs(30));
    start_hold.release();
    for _ in 0..500 {
        if status(&hub, id) == SpaceStatus::Running {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("start did not continue in the background");
}

#[tokio::test(start_paused = true)]
async fn agent_call_human_wait_does_not_use_the_30s_limit_before_an_idle_start() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let mut lim = idle_limits();
    lim.human_wait_s = 60;
    let hub = open(fake, &dir, lim, clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    clock.set(180_000);
    hub.tick(180_000).await;
    for _ in 0..500 {
        if status(&hub, id) == (SpaceStatus::Paused { by_person: false }) {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: false });
    let epoch = hub
        .request_human(id, agent("A"), Private::new("r"), 600_000)
        .unwrap();
    let ran = Arc::new(AtomicBool::new(false));
    let ran_in_work = Arc::clone(&ran);
    let call = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Read, move |_ctx| {
                let ran_in_work = Arc::clone(&ran_in_work);
                async move {
                    ran_in_work.store(true, Ordering::SeqCst);
                    Ok(())
                }
            })
            .await
        })
    };
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert!(!call.is_finished());
    hub.hand_back(id, epoch, None).unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(15), call)
        .await
        .expect("call starts the paused desktop after the hand back")
        .unwrap();
    assert!(outcome.is_ok());
    assert!(ran.load(Ordering::SeqCst));
    assert_eq!(status(&hub, id), SpaceStatus::Running);
}

#[tokio::test(start_paused = true)]
async fn agent_call_human_control_pauses_the_30s_limit() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake));
    let mut lim = limits(3);
    lim.human_wait_s = 60;
    let hub = open_with_backend(backend.clone(), &dir, lim, clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, false).await.unwrap().wait().await.unwrap();
    let start_hold = backend.hold_next(Op::Start);
    let _start = hub.start(id).await.unwrap();
    start_hold.entered().await;
    let started = tokio::time::Instant::now();
    let call = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
                .await
        })
    };
    tokio::time::sleep(Duration::from_secs(20)).await;
    let taken = hub.take(id).await.unwrap();
    tokio::time::sleep(Duration::from_secs(25)).await;
    assert!(!call.is_finished());
    hub.hand_back(id, taken.epoch, None).unwrap();
    let handed_back = tokio::time::Instant::now();
    let outcome = tokio::time::timeout(Duration::from_secs(15), call)
        .await
        .expect("call returns at the shifted limit")
        .unwrap();
    assert_eq!(outcome.unwrap_err().code, ErrorCode::SpaceBusy);
    assert_eq!(handed_back.elapsed(), Duration::from_secs(10));
    assert_eq!(started.elapsed(), Duration::from_secs(55));
    start_hold.release();
    for _ in 0..500 {
        if status(&hub, id) == SpaceStatus::Running {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("start did not finish in the background");
}
