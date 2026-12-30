use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::SpaceStatus;
use pasokon_core::{CallKind, CoreError, ErrorCode, Owner, WRITER_HOLD_MS};
use tokio::sync::Notify;

use crate::support::{ManualClock, agent, create_desk, limits, open, status, view};

#[tokio::test(start_paused = true)]
async fn call_waits_for_human_then_returns_human_in_control() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let mut lim = limits(3);
    lim.human_wait_s = 1;
    let hub = open(fake, &dir, lim, clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.take(id).await.unwrap();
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
    assert_eq!(error.code, ErrorCode::HumanInControl);
    assert_eq!(error.message, "Human is in control.");
    assert!(!ran.load(Ordering::SeqCst));
}

#[tokio::test(start_paused = true)]
async fn call_waits_for_an_operation_then_returns_space_busy() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let guard = fake.hold_create();
    let (id, handle) = hub
        .create("Desk", pasokon_core::Guest::Linux, None)
        .await
        .unwrap();
    let error = hub
        .run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    hub.cancel_create(id).await.unwrap();
    assert!(handle.wait().await.is_err());
    drop(guard);
}

#[tokio::test]
async fn call_during_delete_ends_in_space_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let delete = hub.delete(id).await.unwrap();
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
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
    assert!(!ran.load(Ordering::SeqCst));
    delete.wait().await.unwrap();
}

#[tokio::test]
async fn call_is_refused_when_person_paused_stopped_or_failed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    let error = hub
        .run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);
    assert_eq!(error.message, "A person paused this desktop.");

    hub.stop(id).await.unwrap().wait().await.unwrap();
    let error = hub
        .run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);

    fake.fail_next(
        Op::Pause,
        CoreError::new(ErrorCode::BackendFailed, "pause failed"),
    );
    let _ = hub.pause(id, true).await.unwrap().wait().await;
    assert!(matches!(status(&hub, id), SpaceStatus::Failed { .. }));
    let error = hub
        .run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);
}

#[tokio::test]
async fn writer_pen_blocks_other_agents_changes_but_not_reads() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let change = {
        let hub = Arc::clone(&hub);
        let started = Arc::clone(&started);
        let release = Arc::clone(&release);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Change, move |_ctx| {
                let started = Arc::clone(&started);
                let release = Arc::clone(&release);
                async move {
                    started.notify_one();
                    release.notified().await;
                    Ok(())
                }
            })
            .await
        })
    };
    started.notified().await;
    let error = hub
        .run_call(id, agent("B"), CallKind::Change, |_ctx| async { Ok(()) })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    assert_eq!(error.message, "Another agent is changing the space.");
    hub.run_call(id, agent("B"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap();
    release.notify_one();
    change.await.unwrap().unwrap();
}

#[tokio::test]
async fn aborted_change_ends_its_guard_and_updates_last_active_at() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    clock.set(2_000);
    let started = Arc::new(Notify::new());
    let task = {
        let hub = Arc::clone(&hub);
        let started = Arc::clone(&started);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Change, move |_ctx| {
                let started = Arc::clone(&started);
                async move {
                    started.notify_one();
                    std::future::pending::<Result<(), CoreError>>().await
                }
            })
            .await
        })
    };
    started.notified().await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert_eq!(view(&hub, id).last_active_at, 2_000);
    clock.advance(WRITER_HOLD_MS + 1);
    assert_eq!(view(&hub, id).lease.pen_holder, None);

    clock.set(4_000);
    hub.run_call(id, agent("B"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap();
    assert_eq!(view(&hub, id).last_active_at, 4_000);
}

async fn panic_work() -> Result<(), CoreError> {
    panic!("work panicked")
}

#[tokio::test]
async fn panicking_work_still_releases_the_change() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    let task = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Change, |_ctx| panic_work())
                .await
        })
    };
    assert!(task.await.unwrap_err().is_panic());
    clock.advance(WRITER_HOLD_MS + 1);
    assert_eq!(view(&hub, id).lease.pen_holder, None);
}

#[tokio::test(start_paused = true)]
async fn a_late_end_of_an_old_change_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let old_started = Arc::new(Notify::new());
    let mut old = Box::pin({
        let hub = Arc::clone(&hub);
        let old_started = Arc::clone(&old_started);
        async move {
            hub.run_call(id, agent("A"), CallKind::Change, move |_ctx| {
                let old_started = Arc::clone(&old_started);
                async move {
                    old_started.notify_one();
                    std::future::pending::<Result<(), CoreError>>().await
                }
            })
            .await
        }
    });
    tokio::select! {
        _ = old_started.notified() => {}
        result = &mut old => panic!("old call ended early: {result:?}"),
    }
    let taken = hub.take(id).await.unwrap();
    hub.hand_back(id, taken.epoch, None).unwrap();
    let b_started = Arc::new(Notify::new());
    let b_release = Arc::new(Notify::new());
    let new = {
        let hub = Arc::clone(&hub);
        let b_started = Arc::clone(&b_started);
        let b_release = Arc::clone(&b_release);
        tokio::spawn(async move {
            hub.run_call(id, agent("B"), CallKind::Change, move |_ctx| {
                let b_started = Arc::clone(&b_started);
                let b_release = Arc::clone(&b_release);
                async move {
                    b_started.notify_one();
                    b_release.notified().await;
                    Ok(())
                }
            })
            .await
        })
    };
    b_started.notified().await;
    let before = view(&hub, id);
    assert_eq!(before.lease.owner, Owner::Agent);
    assert_eq!(before.lease.pen_holder.as_deref(), Some("B"));
    let epoch = before.lease.epoch;
    drop(old);
    let after = view(&hub, id);
    assert_eq!(after.lease.owner, Owner::Agent);
    assert_eq!(after.lease.epoch, epoch);
    assert_eq!(after.lease.pen_holder.as_deref(), Some("B"));
    b_release.notify_one();
    new.await.unwrap().unwrap();
}
