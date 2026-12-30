use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::SpaceStatus;
use pasokon_core::{CallKind, Owner};

use crate::support::{ManualClock, agent, create_desk, limits, open, view};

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
