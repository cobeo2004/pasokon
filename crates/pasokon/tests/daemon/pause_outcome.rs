use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::SpaceStatus;
use pasokon_core::{CallKind, CoreError, ErrorCode, Power, SpaceId};

use crate::support::{ManualClock, agent, create_desk, limits, open, saved_state, status};

fn boom() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "pause failed")
}

async fn backend_power(fake: &FakeBackend, id: SpaceId) -> Option<Power> {
    fake.list()
        .await
        .unwrap()
        .into_iter()
        .find(|space| space.runtime.name == id.container_name())
        .map(|space| space.runtime.power)
}

fn saved_flag(dir: &tempfile::TempDir, id: SpaceId) -> bool {
    saved_state(dir)
        .unwrap()
        .spaces
        .get(&id)
        .unwrap()
        .paused_by_person
}

#[tokio::test]
async fn pause_that_paused_then_errored_stays_a_person_pause() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fake.pause(id).await.unwrap();
    hub.refresh().await;
    fake.fail_next(Op::Pause, boom());
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: true });
    assert!(saved_flag(&dir, id));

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
    assert_eq!(error.message, "A person paused this desktop.");
    assert!(!ran.load(Ordering::SeqCst));
    assert_eq!(backend_power(&fake, id).await, Some(Power::Paused));
}

#[tokio::test]
async fn pause_answer_is_error_when_the_list_fails_even_if_last_known_paused() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fake.pause(id).await.unwrap();
    hub.refresh().await;
    fake.fail_next(Op::Pause, boom());
    fake.fail_next(
        Op::List,
        CoreError::new(ErrorCode::BackendFailed, "list failed"),
    );
    let error = hub.pause(id, true).await.unwrap().wait().await.unwrap_err();
    assert_eq!(error.message, "pause failed");
    assert!(saved_flag(&dir, id));

    hub.refresh().await;
    let error = hub
        .run_call(id, agent("A"), CallKind::Read, |_ctx| async { Ok(()) })
        .await
        .unwrap_err();
    assert_eq!(error.message, "A person paused this desktop.");
    assert_eq!(backend_power(&fake, id).await, Some(Power::Paused));
}

#[tokio::test]
async fn pause_error_while_running_restores_flag_and_agent_call_works() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    fake.fail_next(Op::Pause, boom());
    let error = hub.pause(id, true).await.unwrap().wait().await.unwrap_err();
    assert_eq!(error.message, "pause failed");
    assert!(!saved_flag(&dir, id));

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
    assert_eq!(backend_power(&fake, id).await, Some(Power::Running));
}

#[tokio::test]
async fn failed_person_pause_restores_the_earlier_true_flag() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.pause(id, true).await.unwrap().wait().await.unwrap();
    assert!(saved_flag(&dir, id));

    fake.start(id).await.unwrap();
    hub.refresh().await;
    assert_eq!(backend_power(&fake, id).await, Some(Power::Running));
    fake.fail_next(Op::Pause, boom());
    let error = hub.pause(id, true).await.unwrap().wait().await.unwrap_err();
    assert_eq!(error.message, "pause failed");
    assert!(saved_flag(&dir, id));
    assert_eq!(backend_power(&fake, id).await, Some(Power::Running));
}
