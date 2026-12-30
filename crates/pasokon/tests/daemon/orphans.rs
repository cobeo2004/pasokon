use std::sync::Arc;

use pasokon::backend::SpaceRuntime;
use pasokon::backend::fake::{Call, FakeBackend};
use pasokon::daemon::SpaceStatus;
use pasokon_core::{ErrorCode, Power, Runtime, SpaceId};

use crate::support::{ManualClock, limits, open, record_runtime, saved_state};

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
            .any(|call| matches!(call, Call::Delete(_) | Call::Stop(_)))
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
    assert!(
        fake.calls()
            .iter()
            .any(|call| matches!(call, Call::Delete(id) if *id == space))
    );
    let error = hub.delete_orphan("missing").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
}
