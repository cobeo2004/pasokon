use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, SpaceStatus, run_timers};
use pasokon_core::{Owner, Private};
use tokio_util::sync::CancellationToken;

use crate::support::{
    ManualClock, agent, create_desk, limits, open, saved_state, status, store, view,
};

#[tokio::test]
async fn restart_keeps_a_person_in_control() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    let taken = hub.take(id).await.unwrap();
    drop(hub);

    let reopened = Hub::open(Arc::new(fake), store(&dir), limits(3), clock)
        .await
        .unwrap();
    let view = view(&reopened, id);
    assert_eq!(view.lease.owner, Owner::Human);
    assert_eq!(view.lease.epoch, taken.epoch);
    assert_eq!(view.status, SpaceStatus::Running);
    assert_eq!(
        saved_state(&dir)
            .unwrap()
            .spaces
            .get(&id)
            .unwrap()
            .lease
            .owner(),
        Owner::Human
    );
}

#[tokio::test]
async fn restart_keeps_a_persons_pause_marked() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    drop(hub);
    let reopened = Hub::open(Arc::new(fake), store(&dir), limits(3), clock)
        .await
        .unwrap();
    assert_eq!(
        status(&reopened, id),
        SpaceStatus::Paused { by_person: true }
    );
}

#[tokio::test]
async fn request_that_expired_while_off_expires_on_the_first_tick() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 60_000)
        .unwrap();
    drop(hub);
    clock.set(70_000);
    let reopened = Hub::open(
        Arc::new(FakeBackend::new(8_192, 0)),
        store(&dir),
        limits(3),
        clock,
    )
    .await
    .unwrap();
    let before = view(&reopened, id);
    assert_eq!(before.lease.owner, Owner::AgentRequestedHuman);
    assert_eq!(
        before.lease.request.as_ref().map(|request| request.waiting),
        Some(true)
    );
    reopened.tick(70_000).await;
    let after = view(&reopened, id);
    assert_eq!(after.lease.owner, Owner::Human);
    assert_eq!(
        after.lease.request.as_ref().map(|request| request.waiting),
        Some(false)
    );
    let saved = saved_state(&dir).unwrap();
    let record = saved.spaces.get(&id).unwrap();
    assert_eq!(record.lease.owner(), Owner::Human);
    assert_eq!(
        record.lease.request().map(|request| request.waiting),
        Some(false)
    );
}

#[tokio::test]
async fn shutdown_saves_state_and_leaves_spaces_running() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let shutdown = CancellationToken::new();
    let task = {
        let hub = Arc::clone(&hub);
        let shutdown = shutdown.clone();
        tokio::spawn(async move { run_timers(hub, shutdown).await })
    };
    shutdown.cancel();
    task.await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    assert!(saved_state(&dir).unwrap().spaces.contains_key(&id));
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| matches!(call, (op, _) if matches!(op, Op::Stop | Op::Pause)))
    );
}
