use pasokon::backend::{CreatePhase, SpaceBackend, live_spaces};
use pasokon_core::{ErrorCode, Power};

use super::cancel::{cancel_at_connecting, cancel_at_start};
use super::create::{create, create_observed};
use super::helpers::{
    MEMORY_MB, assert_absent_ops, assert_code, assert_existing_create_refused, connect_ok, power_of,
};
use super::random_space_id;

/// Checks every cell of the Space backend rules table against `backend`.
pub async fn check_all(backend: &dyn SpaceBackend) {
    let id = random_space_id();
    let absent = random_space_id();
    backend.cancel_create(absent).await.unwrap();
    assert_absent_ops(backend, absent).await;

    let (created, phases) = create_observed(backend, id).await;
    assert_eq!(created.runtime.name, id.container_name());
    assert_eq!(created.runtime.power, Power::Running);
    assert_eq!(created.memory_mb, MEMORY_MB);
    assert!(phases.contains(&CreatePhase::Creating));
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    let found = backend.list().await.unwrap();
    let matching = found
        .iter()
        .filter(|space| space.runtime.name == id.container_name())
        .count();
    assert_eq!(matching, 1);
    assert!(live_spaces(&found).iter().any(|space| {
        space.id == id && space.power == Power::Running && space.memory_mb == MEMORY_MB
    }));
    backend.cancel_create(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    connect_ok(backend, id).await;
    backend.logs(id).await.expect("logs running");

    // running: start ok unchanged, connect ok, duplicate create refused.
    backend.start(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    connect_ok(backend, id).await;
    assert_existing_create_refused(backend, id, "create while running").await;
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    connect_ok(backend, id).await;

    // pause running -> paused; pause paused ok unchanged; connect refused.
    backend.pause(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Paused));
    backend.logs(id).await.expect("logs paused");
    assert_code(
        backend.connect(id).await,
        ErrorCode::SpaceNotRunning,
        "connect paused",
    );
    backend.pause(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Paused));
    assert_existing_create_refused(backend, id, "create while paused").await;
    assert_eq!(power_of(backend, id).await, Some(Power::Paused));

    // start paused -> running.
    backend.start(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    connect_ok(backend, id).await;

    // stop running -> stopped; list says stopped; stop stopped ok unchanged.
    backend.stop(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Stopped));
    backend.logs(id).await.expect("logs stopped");
    assert_code(
        backend.connect(id).await,
        ErrorCode::SpaceNotRunning,
        "connect stopped",
    );
    backend.stop(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Stopped));

    // pause stopped -> space_not_running; create while stopped refused.
    assert_code(
        backend.pause(id).await,
        ErrorCode::SpaceNotRunning,
        "pause stopped",
    );
    assert_existing_create_refused(backend, id, "create while stopped").await;
    assert_eq!(power_of(backend, id).await, Some(Power::Stopped));

    // start stopped -> running; pause then stop paused -> stopped.
    backend.start(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    backend.pause(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Paused));
    backend.stop(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Stopped));

    // start -> running, delete while running -> gone; list no longer has it.
    backend.start(id).await.unwrap();
    backend.delete(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, None);
    assert_absent_ops(backend, id).await;

    // delete paused -> gone.
    let paused_id = random_space_id();
    create(backend, paused_id).await;
    backend.pause(paused_id).await.unwrap();
    backend.delete(paused_id).await.unwrap();
    assert_eq!(power_of(backend, paused_id).await, None);

    // delete stopped -> gone.
    let stopped_id = random_space_id();
    create(backend, stopped_id).await;
    backend.stop(stopped_id).await.unwrap();
    backend.delete(stopped_id).await.unwrap();
    assert_eq!(power_of(backend, stopped_id).await, None);

    let early = random_space_id();
    cancel_at_start(backend, early).await;
    let connecting = random_space_id();
    cancel_at_connecting(backend, connecting).await;
}
