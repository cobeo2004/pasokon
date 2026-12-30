use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CallKind, CoreError, ErrorCode, Limits, Owner, Private, SpaceId};

use crate::support::{
    ManualClock, agent, create_desk, create_stopped, fail_disk, limits, open, restore_disk, status,
    view,
};

async fn wait_until<F>(hub: &Arc<Hub>, mut ready: F)
where
    F: FnMut(&Arc<Hub>) -> bool,
{
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if ready(hub) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("condition reached");
}

#[tokio::test]
async fn failures_do_not_lock_people_out_of_a_running_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fake.fail_next(
        Op::Pause,
        CoreError::new(ErrorCode::BackendFailed, "pause failed"),
    );
    let error = hub.pause(id, true).await.unwrap().wait().await.unwrap_err();
    assert_eq!(error.message, "pause failed");
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "pause failed".to_string(),
        }
    );

    let ran = Arc::new(AtomicBool::new(false));
    let ran_in_work = Arc::clone(&ran);
    hub.run_call(id, agent("A"), CallKind::Read, move |_ctx| {
        let ran_in_work = Arc::clone(&ran_in_work);
        async move {
            ran_in_work.store(true, Ordering::SeqCst);
            Ok(())
        }
    })
    .await
    .unwrap();
    assert!(ran.load(Ordering::SeqCst));
    assert!(matches!(status(&hub, id), SpaceStatus::Failed { .. }));

    let taken = hub.take(id).await.unwrap();
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
    assert!(matches!(status(&hub, id), SpaceStatus::Failed { .. }));
    hub.hand_back(id, taken.epoch, None).unwrap();
    hub.request_human(id, agent("A"), Private::new("reason"), 60_000)
        .expect("a failed but running desktop can be requested");
    assert_eq!(view(&hub, id).lease.owner, Owner::AgentRequestedHuman);
    assert!(matches!(status(&hub, id), SpaceStatus::Failed { .. }));

    let second = create_desk(&hub, "Second").await;
    fake.fail_next(
        Op::Stop,
        CoreError::new(ErrorCode::BackendFailed, "stop failed"),
    );
    let _ = hub.stop(second).await.unwrap().wait().await;
    assert_eq!(
        status(&hub, second),
        SpaceStatus::Failed {
            message: "stop failed".to_string(),
        }
    );
    hub.run_call(second, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap();
    hub.take(second).await.unwrap();
    assert_eq!(view(&hub, second).lease.owner, Owner::Human);
}

#[tokio::test]
async fn failed_idle_pause_is_not_a_failure_and_retries_after_idle_time() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(60_000));
    let fake = FakeBackend::new(8_192, 0);
    let idle_limits = Limits {
        max_running: 3,
        idle_suspend_minutes: 1,
        ..Limits::default()
    };
    let hub = open(fake.clone(), &dir, idle_limits, clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    clock.set(180_000);
    fake.fail_next(
        Op::Pause,
        CoreError::new(ErrorCode::BackendFailed, "pause failed"),
    );
    hub.tick(180_000).await;
    wait_until(&hub, |hub| {
        let view = view(hub, id);
        view.status == SpaceStatus::Running && view.last_active_at == 180_000
    })
    .await;
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    assert_eq!(view(&hub, id).last_active_at, 180_000);

    clock.set(181_000);
    hub.tick(181_000).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(status(&hub, id), SpaceStatus::Running);

    clock.set(240_000);
    hub.tick(240_000).await;
    wait_until(&hub, |hub| {
        status(hub, id) == (SpaceStatus::Paused { by_person: false })
    })
    .await;
}

#[tokio::test]
async fn request_human_is_space_not_running_when_nobody_can_take_it() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let missing = SpaceId::from_bytes([9; 8]);
    let error = hub
        .request_human(missing, agent("A"), Private::new("reason"), 60_000)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);

    let stopped = create_stopped(&hub, "Stopped").await;
    let error = hub
        .request_human(stopped, agent("A"), Private::new("reason"), 60_000)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);

    let failed = create_stopped(&hub, "Failed").await;
    fake.fail_next(
        Op::Pause,
        CoreError::new(ErrorCode::BackendFailed, "pause failed"),
    );
    let _ = hub.pause(failed, true).await.unwrap().wait().await;
    assert!(matches!(status(&hub, failed), SpaceStatus::Failed { .. }));
    let error = hub
        .request_human(failed, agent("A"), Private::new("reason"), 60_000)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotRunning);

    let paused = create_desk(&hub, "Paused").await;
    hub.pause(paused, true).await.unwrap().wait().await.unwrap();
    hub.request_human(paused, agent("A"), Private::new("reason"), 60_000)
        .expect("paused space can be requested");
}

#[tokio::test]
async fn request_human_cancels_only_after_its_save_works() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let started = Arc::new(AtomicBool::new(false));
    let call = {
        let hub = Arc::clone(&hub);
        let started = Arc::clone(&started);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Change, move |_ctx| {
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
    fail_disk(&dir);
    let error = hub
        .request_human(id, agent("B"), Private::new("reason"), 60_000)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The change could not be saved.");
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert!(!call.is_finished());
    assert_eq!(view(&hub, id).lease.owner, Owner::Agent);
    restore_disk(&dir);
    call.abort();
    let _ = call.await;
}

#[tokio::test]
async fn take_cancels_running_calls_even_when_the_disk_fails() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let started = Arc::new(AtomicBool::new(false));
    let call = {
        let hub = Arc::clone(&hub);
        let started = Arc::clone(&started);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Change, move |_ctx| {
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
    fail_disk(&dir);
    let outcome = hub.take(id).await.unwrap();
    assert!(!outcome.saved);
    let error = call.await.unwrap().unwrap_err();
    assert_eq!(error.code, ErrorCode::HumanInControl);
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
    restore_disk(&dir);
}
