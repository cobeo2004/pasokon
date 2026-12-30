use std::sync::Arc;

use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::SpaceStatus;
use pasokon_core::{CallKind, CoreError, ErrorCode, Limits, Power};

use crate::support::{
    ManualClock, TestBackend, agent, create_desk, limits, open, open_with_backend, saved_state,
    status,
};

#[tokio::test]
async fn restart_and_reset_are_refused_at_the_limit_without_touching_a_paused_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(16_384, 0);
    let hub = open(fake.clone(), &dir, limits(1), clock).await;
    let paused = create_desk(&hub, "Paused").await;
    hub.pause(paused, true).await.unwrap().wait().await.unwrap();
    create_desk(&hub, "Running").await;
    for op in ["restart", "reset"] {
        let error = match op {
            "restart" => match hub.restart(paused).await {
                Err(error) => error,
                Ok(_) => panic!("restart must be refused"),
            },
            _ => match hub.reset(paused).await {
                Err(error) => error,
                Ok(_) => panic!("reset must be refused"),
            },
        };
        assert_eq!(error.code, ErrorCode::SpaceLimitReached, "{op}");
        assert_eq!(
            status(&hub, paused),
            SpaceStatus::Paused { by_person: true },
            "{op}"
        );
        assert!(
            saved_state(&dir)
                .unwrap()
                .spaces
                .get(&paused)
                .unwrap()
                .paused_by_person,
            "{op}"
        );
        assert!(
            !fake
                .calls()
                .iter()
                .any(|(op, _)| matches!(op, Op::Stop | Op::Delete)),
            "{op}: backend must not be touched"
        );
    }
}

#[tokio::test]
async fn restart_and_reset_of_a_running_desktop_work_at_limit_one() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(16_384, 0);
    let hub = open(fake.clone(), &dir, limits(1), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.restart(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    hub.reset(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    let listed = fake.list().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].runtime.power, Power::Running);
}

#[tokio::test]
async fn restart_and_reset_work_when_only_one_desktop_fits_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(2_560, 0);
    let memory_limits = Limits {
        max_running: 3,
        memory_mb: 2048,
        ..Limits::default()
    };
    let hub = open(fake, &dir, memory_limits, clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.restart(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    hub.reset(id).await.unwrap().wait().await.unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
}

#[tokio::test]
async fn restart_records_stopped_middle_state_against_a_stale_list() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let stop_hold = backend.hold_next(Op::Stop);
    let restart = hub.restart(id).await.unwrap();
    stop_hold.entered().await;
    let list_hold = backend.hold_next(Op::List);
    let refresh = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.refresh().await })
    };
    list_hold.entered().await;
    let start_hold = backend.hold_next(Op::Start);
    fake.fail_next(
        Op::Start,
        CoreError::new(ErrorCode::BackendFailed, "start failed"),
    );
    stop_hold.release();
    start_hold.entered().await;
    list_hold.release();
    refresh.await.unwrap();
    start_hold.release();
    let error = restart.wait().await.unwrap_err();
    assert_eq!(error.message, "start failed");
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "start failed".to_string(),
        }
    );
    let call = hub
        .run_call(id, agent("A"), CallKind::Read, |_| async { Ok(()) })
        .await;
    assert_eq!(call.unwrap_err().code, ErrorCode::SpaceNotRunning);
    assert_eq!(fake.list().await.unwrap()[0].runtime.power, Power::Stopped);
}

#[tokio::test]
async fn reset_removes_the_runtime_middle_entry_against_a_stale_list() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let delete_hold = backend.hold_next(Op::Delete);
    let reset = hub.reset(id).await.unwrap();
    delete_hold.entered().await;
    let list_hold = backend.hold_next(Op::List);
    let refresh = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.refresh().await })
    };
    list_hold.entered().await;
    let create_hold = backend.hold_next(Op::Create);
    fake.fail_next(
        Op::Create,
        CoreError::new(ErrorCode::BackendFailed, "create failed"),
    );
    delete_hold.release();
    create_hold.entered().await;
    list_hold.release();
    refresh.await.unwrap();
    create_hold.release();
    let error = reset.wait().await.unwrap_err();
    assert_eq!(error.message, "create failed");
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Failed {
            message: "create failed".to_string(),
        }
    );
    let call = hub
        .run_call(id, agent("A"), CallKind::Read, |_| async { Ok(()) })
        .await;
    assert_eq!(call.unwrap_err().code, ErrorCode::SpaceNotRunning);
    let snapshot = hub.snapshot();
    assert_eq!(snapshot.spaces.len(), 1);
    assert!(snapshot.orphans.is_empty());
}
