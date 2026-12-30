//! Fixed-seed random sessions against a paused-time runtime.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Clock, Hub, SpaceStatus};
use pasokon_core::{AgentRef, CallKind, Guest, Limits, Owner, Power, Private, SpaceId};

use crate::support::chaos::{Chaos, Log, Rng, TestClock};
use crate::support::store;

const SEEDS: [u32; 3] = [1, 7_920, 15_839];

async fn session(seed: u32, log: Arc<Log>, worked: Arc<AtomicU32>) {
    let dir = tempfile::tempdir().unwrap();
    let rng = Arc::new(Rng(Mutex::new(seed)));
    let limits = Limits {
        max_running: 2,
        idle_suspend_minutes: 1,
        human_wait_s: 5,
        ..Limits::default()
    };
    let clock: Arc<dyn Clock> = Arc::new(TestClock(tokio::time::Instant::now()));
    let chaos = Arc::new(Chaos {
        inner: FakeBackend::new(16_384, 0),
        rng: rng.clone(),
        on: AtomicBool::new(false),
        busy: Mutex::default(),
        log: log.clone(),
        max: 2,
    });
    let hub = Hub::open(chaos.clone(), store(&dir), limits, clock.clone())
        .await
        .unwrap();
    chaos.on.store(true, SeqCst);
    let end = tokio::time::Instant::now() + Duration::from_secs(90);
    let changing: Arc<Mutex<BTreeMap<SpaceId, BTreeMap<String, u32>>>> = Arc::default();
    let mut tasks = Vec::new();
    {
        let (hub, clock) = (hub.clone(), clock.clone());
        tasks.push(tokio::spawn(async move {
            while tokio::time::Instant::now() < end {
                hub.tick(clock.now()).await;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }));
    }
    for _ in 0..3 {
        let (hub, rng) = (hub.clone(), rng.clone());
        tasks.push(tokio::spawn(async move {
            while tokio::time::Instant::now() < end {
                let millis = u64::from(rng.next(2500));
                tokio::time::sleep(Duration::from_millis(millis)).await;
                let snapshot = hub.snapshot();
                let one = (!snapshot.spaces.is_empty()).then(|| {
                    snapshot.spaces[rng.next(snapshot.spaces.len() as u32) as usize].clone()
                });
                let action = async {
                    match (rng.next(16), one) {
                        (0..=1, _) if snapshot.spaces.len() < 5 => {
                            if let Ok((_, handle)) = hub.create("Desk", Guest::Linux, None).await {
                                let _ = handle.wait().await;
                            }
                        }
                        (2, Some(view)) => {
                            let _ = hub.cancel_create(view.id).await;
                        }
                        (3, Some(view)) => {
                            let _ = hub.start(view.id).await;
                        }
                        (4, Some(view)) => {
                            let _ = hub.pause(view.id, true).await;
                        }
                        (5, Some(view)) => {
                            let _ = hub.stop(view.id).await;
                        }
                        (6, Some(view)) => {
                            let _ = hub.restart(view.id).await;
                        }
                        (7, Some(view)) => {
                            let _ = hub.reset(view.id).await;
                        }
                        (8, Some(view)) => {
                            let _ = hub.delete(view.id).await;
                        }
                        (9, Some(view)) => {
                            let _ = hub.take(view.id).await;
                        }
                        (_, Some(view)) => {
                            let _ = hub.hand_back(view.id, view.lease.epoch, None);
                        }
                        _ => {}
                    }
                };
                if rng.next(3) == 0 {
                    let millis = u64::from(rng.next(600));
                    let _ = tokio::time::timeout(Duration::from_millis(millis), action).await;
                } else {
                    action.await;
                }
            }
        }));
    }
    for name in ["A", "B", "C"] {
        let (hub, rng, log, changing, worked) = (
            hub.clone(),
            rng.clone(),
            log.clone(),
            changing.clone(),
            worked.clone(),
        );
        tasks.push(tokio::spawn(async move {
            while tokio::time::Instant::now() < end {
                let millis = u64::from(rng.next(1500));
                tokio::time::sleep(Duration::from_millis(millis)).await;
                let snapshot = hub.snapshot();
                if snapshot.spaces.is_empty() {
                    continue;
                }
                let view = snapshot.spaces[rng.next(snapshot.spaces.len() as u32) as usize].clone();
                let id = view.id;
                let who = AgentRef {
                    id: name.into(),
                    label: name.into(),
                };
                if rng.next(8) == 0 {
                    let _ = hub.request_human(id, who, Private::new("r"), 3_000);
                    let _ = hub.takeover_status(id, name, 2_000).await;
                    continue;
                }
                let steps = rng.next(20);
                let (hub_work, log_work, changing_work, worked_work) =
                    (hub.clone(), log.clone(), changing.clone(), worked.clone());
                let work = hub.run_call(id, who, CallKind::Change, move |ctx| async move {
                    struct Guard(
                        Arc<Mutex<BTreeMap<SpaceId, BTreeMap<String, u32>>>>,
                        SpaceId,
                        &'static str,
                    );
                    impl Drop for Guard {
                        fn drop(&mut self) {
                            let mut map = self.0.lock().unwrap();
                            if let Some(count) = map
                                .get_mut(&self.1)
                                .and_then(|agents| agents.get_mut(self.2))
                            {
                                *count -= 1;
                            }
                        }
                    }
                    *changing_work
                        .lock()
                        .unwrap()
                        .entry(id)
                        .or_default()
                        .entry(name.to_string())
                        .or_insert(0) += 1;
                    let _guard = Guard(changing_work.clone(), id, name);
                    worked_work.fetch_add(1, SeqCst);
                    for _ in 0..=steps {
                        if let Some(now) =
                            hub_work.snapshot().spaces.iter().find(|view| view.id == id)
                            && (now.lease.owner != Owner::Agent || now.lease.epoch != ctx.epoch)
                        {
                            log_work.bad("agent work ran while it did not have control");
                        }
                        if changing_work.lock().unwrap()[&id]
                            .values()
                            .filter(|count| **count > 0)
                            .count()
                            > 1
                        {
                            log_work.bad("two agents changed one Space at once");
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    Ok(())
                });
                if rng.next(4) == 0 {
                    let millis = u64::from(rng.next(900));
                    let _ = tokio::time::timeout(Duration::from_millis(millis), work).await;
                } else {
                    let _ = work.await;
                }
            }
        }));
    }
    for task in tasks {
        if task.await.is_err() {
            log.bad("an actor panicked");
        }
    }
    chaos.on.store(false, SeqCst);
    tokio::time::sleep(Duration::from_secs(30)).await;
    hub.refresh().await;
    hub.tick(clock.now()).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let snapshot = hub.snapshot();
    let real = chaos.inner.list().await.unwrap();
    for view in &snapshot.spaces {
        let power = real
            .iter()
            .find(|runtime| runtime.runtime.name == view.id.container_name())
            .map(|runtime| runtime.runtime.power);
        match &view.status {
            SpaceStatus::Busy { op, .. } => {
                log.bad(&format!("busy for ever: {op:?}"));
            }
            SpaceStatus::Failed { message } if message.contains("missing") && power.is_some() => {
                log.bad("shown missing but it exists");
            }
            SpaceStatus::Running if power != Some(Power::Running) => {
                log.bad("shown running but it is not");
            }
            SpaceStatus::Stopped if power != Some(Power::Stopped) => {
                log.bad("shown stopped but it is not");
            }
            _ => {}
        }
    }
    for runtime in &real {
        if !snapshot
            .spaces
            .iter()
            .any(|view| view.id.container_name() == runtime.runtime.name)
        {
            log.bad("a desktop is left without a record");
        }
    }
    for view in &snapshot.spaces {
        match hub.delete(view.id).await {
            Ok(handle) => {
                if handle.wait().await.is_err() {
                    log.bad("final delete failed");
                }
            }
            Err(_) => log.bad("final delete refused"),
        }
    }
    for runtime in chaos.inner.list().await.unwrap() {
        let _ = hub.delete_orphan(&runtime.runtime.runtime_id).await;
    }
    for _ in 0..2 {
        match hub.create("Z", Guest::Linux, None).await {
            Ok((_, handle)) => {
                let _ = handle.wait().await;
            }
            Err(error) => log.bad(&format!("a gate place is lost: {}", error.message)),
        }
    }
    hub.tick(clock.now() + 60_000).await;
    let again = Hub::open(chaos.clone(), store(&dir), limits, clock)
        .await
        .unwrap();
    if again.snapshot().spaces.len() != 2 {
        log.bad("the saved file differs");
    }
}

#[test]
fn random_sessions_keep_the_hub_consistent() {
    for seed in SEEDS {
        let log = Arc::new(Log::default());
        let worked = Arc::new(AtomicU32::new(0));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(session(seed, log.clone(), worked));
        let problems = log.take();
        assert!(problems.is_empty(), "seed {seed}: {problems:?}");
    }
}
