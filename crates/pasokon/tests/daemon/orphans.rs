use std::sync::Arc;

use pasokon::backend::SpaceRuntime;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::SpaceStatus;
use pasokon_core::{ErrorCode, Power, Runtime, SpaceId};

use crate::support::{
    ManualClock, TestBackend, limits, open, open_with_backend, record_runtime, saved_state,
};

fn id(number: u64) -> SpaceId {
    SpaceId::from_bytes(number.to_be_bytes())
}

#[tokio::test]
async fn opening_reports_orphans_without_deleting_them() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let space = id(7);
    record_runtime(&fake, space, Power::Running);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let snapshot = hub.snapshot();
    assert!(snapshot.spaces.is_empty());
    assert_eq!(snapshot.orphans.len(), 1);
    assert_eq!(snapshot.orphans[0].runtime_id, format!("fake-{space}"));
    assert_eq!(snapshot.orphans[0].name, space.container_name());
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| matches!(call, (op, _) if matches!(op, Op::Delete | Op::Stop)))
    );
}

#[tokio::test]
async fn attach_makes_a_record_for_a_pasokon_container() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let space = id(8);
    record_runtime(&fake, space, Power::Paused);
    let hub = open(fake, &dir, limits(3), clock).await;
    let runtime_id = hub.snapshot().orphans[0].runtime_id.clone();
    let attached = hub.attach(&runtime_id, "Recovered desk").unwrap();
    assert_eq!(attached, space);
    let snapshot = hub.snapshot();
    assert!(snapshot.orphans.is_empty());
    let view = &snapshot.spaces[0];
    assert_eq!(view.id, space);
    assert_eq!(view.name, "Recovered desk");
    assert_eq!(view.status, SpaceStatus::Paused { by_person: false });
    assert!(snapshot.spaces.iter().any(|view| view.id == space));
    assert!(saved_state(&dir).unwrap().spaces.contains_key(&space));
}

#[tokio::test]
async fn attach_rejects_other_names_and_unknown_runtime_ids() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    fake.add(SpaceRuntime {
        runtime: Runtime {
            runtime_id: "foreign".to_string(),
            name: "someone-else".to_string(),
            power: Power::Running,
            created_at: Some(1),
        },
        memory_mb: 2048,
    });
    let hub = open(fake, &dir, limits(3), clock).await;
    let error = hub.attach("foreign", "Desk").unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    let error = hub.attach("missing", "Desk").unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
    assert!(hub.snapshot().spaces.is_empty());
}

#[tokio::test]
async fn stop_and_delete_orphan_are_explicit_and_by_runtime_id() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let space = id(9);
    record_runtime(&fake, space, Power::Running);
    let hub = open(fake.clone(), &dir, limits(3), clock).await;
    let runtime_id = hub.snapshot().orphans[0].runtime_id.clone();
    hub.stop_orphan(&runtime_id).await.unwrap();
    let snapshot = hub.snapshot();
    assert_eq!(snapshot.orphans.len(), 1);
    assert_eq!(snapshot.orphans[0].power, Power::Stopped);
    let error = hub.stop_orphan("missing").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
    hub.delete_orphan(&runtime_id).await.unwrap();
    assert!(hub.snapshot().orphans.is_empty());
    assert!(fake.calls().iter().any(
        |call| matches!(call, (op, call_space) if *op == Op::Delete && *call_space == Some(space))
    ));
    let error = hub.delete_orphan("missing").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
}

#[tokio::test]
async fn orphan_operations_are_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let space = id(12);
    record_runtime(&fake, space, Power::Running);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let runtime_id = hub.snapshot().orphans[0].runtime_id.clone();
    let stop_hold = backend.hold_next(Op::Stop);
    let stop = {
        let hub = Arc::clone(&hub);
        let runtime_id = runtime_id.clone();
        tokio::spawn(async move { hub.stop_orphan(&runtime_id).await })
    };
    stop_hold.entered().await;
    assert_eq!(
        hub.stop_orphan(&runtime_id).await.unwrap_err().code,
        ErrorCode::SpaceBusy
    );
    assert_eq!(
        hub.attach(&runtime_id, "Desk").unwrap_err().code,
        ErrorCode::SpaceBusy
    );
    assert_eq!(
        hub.delete_orphan(&runtime_id).await.unwrap_err().code,
        ErrorCode::SpaceBusy
    );
    stop_hold.release();
    stop.await.unwrap().unwrap();

    let delete_hold = backend.hold_next(Op::Delete);
    let delete = {
        let hub = Arc::clone(&hub);
        let runtime_id = runtime_id.clone();
        tokio::spawn(async move { hub.delete_orphan(&runtime_id).await })
    };
    delete_hold.entered().await;
    assert_eq!(
        hub.attach(&runtime_id, "Desk").unwrap_err().code,
        ErrorCode::SpaceBusy
    );
    assert_eq!(
        hub.delete_orphan(&runtime_id).await.unwrap_err().code,
        ErrorCode::SpaceBusy
    );
    delete_hold.release();
    delete.await.unwrap().unwrap();
    assert!(hub.attach(&runtime_id, "Desk").is_err());
}

#[tokio::test]
async fn dropped_caller_during_orphan_stop_still_clears_busy() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let space = id(13);
    record_runtime(&fake, space, Power::Running);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let runtime_id = hub.snapshot().orphans[0].runtime_id.clone();
    let stop_hold = backend.hold_next(Op::Stop);
    let caller = {
        let hub = Arc::clone(&hub);
        let runtime_id = runtime_id.clone();
        tokio::spawn(async move { hub.stop_orphan(&runtime_id).await })
    };
    stop_hold.entered().await;
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    stop_hold.release();
    for _ in 0..200 {
        if hub
            .snapshot()
            .orphans
            .iter()
            .any(|orphan| orphan.power == Power::Stopped)
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(hub.snapshot().orphans[0].power, Power::Stopped);
    assert_eq!(hub.attach(&runtime_id, "Recovered").unwrap(), space);
}

#[tokio::test]
async fn a_panicking_orphan_stop_returns_error_and_clears_busy() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let space = id(14);
    record_runtime(&fake, space, Power::Running);
    let backend = Arc::new(TestBackend::new(fake));
    let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
    let runtime_id = hub.snapshot().orphans[0].runtime_id.clone();
    backend.panic_next(Op::Stop);
    let error = hub.stop_orphan(&runtime_id).await.unwrap_err();
    assert_eq!(error.message, "The operation stopped unexpectedly.");
    assert_eq!(hub.snapshot().orphans.len(), 1);
    assert_eq!(hub.attach(&runtime_id, "Recovered").unwrap(), space);
}

#[tokio::test]
async fn stale_list_does_not_bring_back_a_stopped_or_deleted_orphan() {
    for op in ["stop", "delete"] {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(1_000));
        let fake = FakeBackend::new(8_192, 0);
        let space = id(15);
        record_runtime(&fake, space, Power::Running);
        let backend = Arc::new(TestBackend::new(fake));
        let hub = open_with_backend(backend.clone(), &dir, limits(3), clock).await;
        let runtime_id = hub.snapshot().orphans[0].runtime_id.clone();
        let list_hold = backend.hold_next(Op::List);
        let refresh = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move { hub.refresh().await })
        };
        list_hold.entered().await;
        if op == "stop" {
            hub.stop_orphan(&runtime_id).await.unwrap();
        } else {
            hub.delete_orphan(&runtime_id).await.unwrap();
        }
        list_hold.release();
        refresh.await.unwrap();
        let snapshot = hub.snapshot();
        if op == "stop" {
            assert_eq!(snapshot.orphans.len(), 1, "{op}");
            assert_eq!(snapshot.orphans[0].power, Power::Stopped, "{op}");
        } else {
            assert!(snapshot.orphans.is_empty(), "{op}");
        }
    }
}
