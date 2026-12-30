use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::SpaceStatus;
use pasokon_core::{CallKind, CoreError, ErrorCode, Owner, WRITER_HOLD_MS};
use tokio::sync::Notify;

use crate::support::{ManualClock, agent, create_desk, limits, open, view};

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

    hub.start(id).await.unwrap().wait().await.unwrap();
    fake.fail_next(
        Op::Pause,
        CoreError::new(ErrorCode::BackendFailed, "pause failed"),
    );
    let _ = hub.pause(id, false).await.unwrap().wait().await;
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

struct ActiveWork {
    active: Arc<Mutex<BTreeMap<String, usize>>>,
    agent_id: String,
}

impl Drop for ActiveWork {
    fn drop(&mut self) {
        let mut map = match self.active.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(count) = map.get_mut(&self.agent_id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                map.remove(&self.agent_id);
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_hundred_calls_from_three_agents_respect_control_and_the_pen() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let in_control = Arc::new(AtomicBool::new(false));
    let violation = Arc::new(AtomicBool::new(false));
    let ran = Arc::new(AtomicUsize::new(0));
    let active = Arc::new(Mutex::new(BTreeMap::<String, usize>::new()));
    let controller = {
        let hub = Arc::clone(&hub);
        let in_control = Arc::clone(&in_control);
        tokio::spawn(async move {
            for _ in 0..20 {
                for _ in 0..7 {
                    tokio::task::yield_now().await;
                }
                let Ok(taken) = hub.take(id).await else {
                    continue;
                };
                in_control.store(true, Ordering::SeqCst);
                for _ in 0..5 {
                    tokio::task::yield_now().await;
                }
                in_control.store(false, Ordering::SeqCst);
                let _ = hub.hand_back(id, taken.epoch, None);
            }
        })
    };
    let mut tasks = Vec::new();
    for index in 0..200 {
        let hub = Arc::clone(&hub);
        let in_control = Arc::clone(&in_control);
        let violation = Arc::clone(&violation);
        let ran = Arc::clone(&ran);
        let active = Arc::clone(&active);
        let agent_id = format!("agent-{}", index % 3);
        tasks.push(tokio::spawn(async move {
            let work_agent = agent_id.clone();
            hub.run_call(id, agent(&agent_id), CallKind::Change, move |_ctx| {
                let in_control = Arc::clone(&in_control);
                let violation = Arc::clone(&violation);
                let ran = Arc::clone(&ran);
                let active = Arc::clone(&active);
                let my_id = work_agent.clone();
                async move {
                    if in_control.load(Ordering::SeqCst) {
                        violation.store(true, Ordering::SeqCst);
                    }
                    let _active = {
                        let mut map = active.lock().unwrap();
                        if map
                            .iter()
                            .any(|(other, count)| *count > 0 && other != &my_id)
                        {
                            violation.store(true, Ordering::SeqCst);
                        }
                        *map.entry(my_id.clone()).or_insert(0) += 1;
                        ActiveWork {
                            active: Arc::clone(&active),
                            agent_id: my_id.clone(),
                        }
                    };
                    ran.fetch_add(1, Ordering::SeqCst);
                    for _ in 0..3 {
                        tokio::task::yield_now().await;
                    }
                    Ok(())
                }
            })
            .await
        }));
    }
    for task in tasks {
        let _ = task.await.unwrap();
    }
    controller.await.unwrap();
    assert!(!violation.load(Ordering::SeqCst));
    assert!(ran.load(Ordering::SeqCst) > 0);
    assert_eq!(view(&hub, id).status, SpaceStatus::Running);
    assert_eq!(view(&hub, id).lease.owner, Owner::Agent);
}
