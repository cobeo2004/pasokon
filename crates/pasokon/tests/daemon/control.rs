use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{CallKind, CoreError, ErrorCode, Owner, Private, SpaceId};
use tokio::sync::Notify;

use crate::support::{
    ManualClock, agent, create_desk, fail_disk, limits, open, restore_disk, view,
};

struct OwnerOnDrop {
    hub: Arc<Hub>,
    id: SpaceId,
    seen: Arc<Mutex<Option<Owner>>>,
}

impl Drop for OwnerOnDrop {
    fn drop(&mut self) {
        let owner = self
            .hub
            .snapshot()
            .spaces
            .iter()
            .find(|view| view.id == self.id)
            .map(|view| view.lease.owner);
        *self.seen.lock().unwrap() = owner;
    }
}

#[tokio::test]
async fn take_during_a_running_change_cancels_it_with_owner_already_human() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let started = Arc::new(Notify::new());
    let seen = Arc::new(Mutex::new(None));
    let task = {
        let hub = Arc::clone(&hub);
        let started = Arc::clone(&started);
        let seen = Arc::clone(&seen);
        tokio::spawn(async move {
            let work_hub = Arc::clone(&hub);
            hub.run_call(id, agent("A"), CallKind::Change, move |_ctx| {
                let hub = Arc::clone(&work_hub);
                let started = Arc::clone(&started);
                let seen = Arc::clone(&seen);
                async move {
                    let _drop = OwnerOnDrop { hub, id, seen };
                    started.notify_one();
                    std::future::pending::<Result<(), CoreError>>().await
                }
            })
            .await
        })
    };
    started.notified().await;
    let outcome = hub.take(id).await.unwrap();
    let error = task.await.unwrap().unwrap_err();
    assert_eq!(error.code, ErrorCode::HumanInControl);
    assert_eq!(error.message, "Human is in control.");
    assert_eq!(*seen.lock().unwrap(), Some(Owner::Human));
    let after = view(&hub, id);
    assert_eq!(after.lease.owner, Owner::Human);
    assert_eq!(after.lease.epoch, outcome.epoch);
    assert_eq!(
        after
            .lease
            .last_agent
            .as_ref()
            .map(|seen| seen.agent.id.as_str()),
        Some("A")
    );
}

#[tokio::test]
async fn work_ignoring_the_token_still_lets_take_answer_within_500ms() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let started = Arc::new(AtomicBool::new(false));
    let task = {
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
    let outcome = tokio::time::timeout(Duration::from_millis(500), hub.take(id))
        .await
        .expect("take answers within 500 ms")
        .unwrap();
    assert_eq!(outcome.epoch, 2);
    let error = task.await.unwrap().unwrap_err();
    assert_eq!(error.code, ErrorCode::HumanInControl);
}

#[tokio::test]
async fn call_arriving_during_a_take_waits_then_runs_after_hand_back() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    let take_task = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.take(id).await })
    };
    tokio::task::yield_now().await;
    let ran = Arc::new(AtomicBool::new(false));
    let call_task = {
        let hub = Arc::clone(&hub);
        let ran = Arc::clone(&ran);
        tokio::spawn(async move {
            hub.run_call(id, agent("A"), CallKind::Read, move |ctx| {
                let ran = Arc::clone(&ran);
                async move {
                    ran.store(true, Ordering::SeqCst);
                    Ok(ctx.epoch)
                }
            })
            .await
        })
    };
    tokio::task::yield_now().await;
    assert!(!ran.load(Ordering::SeqCst));
    let outcome = take_task.await.unwrap().unwrap();
    assert!(outcome.start_error.is_none());
    for _ in 0..200 {
        if view(&hub, id).status == SpaceStatus::Running {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(view(&hub, id).status, SpaceStatus::Running);
    tokio::task::yield_now().await;
    assert!(!ran.load(Ordering::SeqCst));
    hub.hand_back(id, outcome.epoch, Some(Private::new("back to you")))
        .unwrap();
    let epoch = call_task.await.unwrap().unwrap();
    assert!(ran.load(Ordering::SeqCst));
    assert_eq!(epoch, view(&hub, id).lease.epoch);
    assert_eq!(view(&hub, id).lease.owner, Owner::Agent);
}

#[tokio::test]
async fn take_with_a_failing_disk_still_gives_control_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fail_disk(&dir);
    let outcome = hub.take(id).await.unwrap();
    assert!(!outcome.saved);
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
    restore_disk(&dir);
}

#[tokio::test]
async fn hand_back_with_a_failing_disk_leaves_the_person_in_control() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let taken = hub.take(id).await.unwrap();
    fail_disk(&dir);
    let error = hub
        .hand_back(id, taken.epoch, Some(Private::new("failed note")))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The change could not be saved.");
    let after = view(&hub, id);
    assert_eq!(after.lease.owner, Owner::Human);
    assert_eq!(after.lease.epoch, taken.epoch);
    restore_disk(&dir);
    hub.hand_back(id, taken.epoch, Some(Private::new("saved note")))
        .unwrap();
    assert_eq!(view(&hub, id).lease.owner, Owner::Agent);
}

#[tokio::test]
async fn request_from_b_while_a_changes_cancels_a_and_gives_control_back() {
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
    let epoch = hub
        .request_human(id, agent("B"), Private::new("Please sign in"), 60_000)
        .unwrap();
    let error = call.await.unwrap().unwrap_err();
    assert_eq!(error.code, ErrorCode::HumanInControl);
    let after = view(&hub, id);
    assert_eq!(after.lease.owner, Owner::AgentRequestedHuman);
    assert_eq!(after.lease.epoch, epoch);
    assert_eq!(
        after
            .lease
            .request
            .as_ref()
            .map(|request| request.agent.id.as_str()),
        Some("B")
    );
    let taken = hub.take(id).await.unwrap();
    assert!(taken.epoch > epoch);
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
}
