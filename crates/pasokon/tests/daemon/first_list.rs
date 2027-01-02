use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::backend::{SpaceBackend, SpaceRuntime};
use pasokon::daemon::{Clock, Hub, SpaceStatus};
use pasokon_core::{Backend, Guest, Lease, Power, Runtime, SpaceId, SpaceRecord, State};

use crate::support::{ManualClock, TestBackend, limits, store};

fn saved_desk(dir: &tempfile::TempDir) -> SpaceId {
    let id = SpaceId::from_bytes([1u8; 8]);
    let record = SpaceRecord {
        id,
        name: "Desk".to_string(),
        backend: Backend::Docker,
        guest: Guest::Linux,
        paused_by_person: false,
        binding: None,
        removed_workspace: None,
        lease: Lease::new(1_000),
        created_at: 1_000,
        last_active_at: 1_000,
        remote_address: None,
        synced: None,
    };
    let mut state = State::new();
    state.add(record).expect("saved record");
    store(dir).save(&state).expect("saved state");
    id
}

fn fake_with_desk(id: SpaceId) -> FakeBackend {
    let fake = FakeBackend::new(8_192, 0);
    fake.add(SpaceRuntime {
        runtime: Runtime {
            runtime_id: "fake-1".to_string(),
            name: id.container_name(),
            power: Power::Running,
            created_at: Some(0),
        },
        memory_mb: 2_048,
    });
    fake
}

fn backend(fake: FakeBackend) -> Arc<TestBackend> {
    Arc::new(TestBackend::new(fake))
}

async fn settle(check: impl Fn() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn first_list_held_lets_open_return_after_five_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let id = saved_desk(&dir);
    let backend = backend(fake_with_desk(id));
    let hold = backend.hold_next(Op::List);
    let started = tokio::time::Instant::now();
    let opening = Hub::open(
        Arc::clone(&backend) as Arc<dyn SpaceBackend>,
        store(&dir),
        limits(3),
        clock,
    );
    let hub = tokio::time::timeout(Duration::from_secs(10), opening)
        .await
        .expect("open returns after the five second limit")
        .expect("hub opens");
    assert_eq!(started.elapsed(), Duration::from_secs(5));
    assert_eq!(
        hub.snapshot().backend_error.as_deref(),
        Some("Docker is not answering.")
    );

    hold.release();
    settle(|| hub.snapshot().backend_error.is_none()).await;
    let snapshot = hub.snapshot();
    assert_eq!(snapshot.backend_error, None);
    let space = snapshot
        .spaces
        .into_iter()
        .find(|space| space.id == id)
        .expect("desk in snapshot");
    assert_eq!(space.status, SpaceStatus::Running);
}

#[tokio::test(start_paused = true)]
async fn a_first_list_panic_before_the_limit_lets_the_next_timer_round_list_again() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let id = saved_desk(&dir);
    let backend = backend(fake_with_desk(id));
    backend.panic_next(Op::List);
    let hub = Hub::open(
        Arc::clone(&backend) as Arc<dyn SpaceBackend>,
        store(&dir),
        limits(3),
        clock.clone(),
    )
    .await
    .expect("hub opens");
    assert_eq!(backend.list_attempts(), 1);
    assert_eq!(hub.snapshot().backend_error, None);

    hub.tick(clock.now()).await;
    settle(|| backend.list_attempts() >= 2).await;
    assert_eq!(backend.list_attempts(), 2);
    settle(|| hub.snapshot().backend_error.is_none()).await;
    let space = hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == id)
        .expect("desk in snapshot");
    assert_eq!(space.status, SpaceStatus::Running);
}

#[tokio::test(start_paused = true)]
async fn a_first_list_panic_after_the_limit_lets_the_next_timer_round_list_again() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let id = saved_desk(&dir);
    let backend = backend(fake_with_desk(id));
    backend.panic_next_after(Op::List, Duration::from_secs(6));
    let started = tokio::time::Instant::now();
    let hub = Hub::open(
        Arc::clone(&backend) as Arc<dyn SpaceBackend>,
        store(&dir),
        limits(3),
        clock.clone(),
    )
    .await
    .expect("hub opens");
    assert_eq!(started.elapsed(), Duration::from_secs(5));
    assert_eq!(backend.list_attempts(), 1);
    assert_eq!(
        hub.snapshot().backend_error.as_deref(),
        Some("Docker is not answering.")
    );

    tokio::time::advance(Duration::from_secs(2)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    hub.tick(clock.now()).await;
    settle(|| backend.list_attempts() >= 2).await;
    assert_eq!(backend.list_attempts(), 2);
    settle(|| hub.snapshot().backend_error.is_none()).await;
    assert_eq!(hub.snapshot().backend_error, None);
}
