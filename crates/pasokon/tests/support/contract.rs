//! The contract every Space backend must pass.

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use pasokon::backend::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceBackend, SpaceRuntime,
    live_spaces,
};
use pasokon_core::{CoreError, ErrorCode, Power, SpaceId};

static NEXT_FALLBACK: AtomicU64 = AtomicU64::new(1);

/// Returns a random Space id.
pub fn random_space_id() -> SpaceId {
    let mut bytes = [0u8; 8];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom")
        && file.read_exact(&mut bytes).is_ok()
    {
        return SpaceId::from_bytes(bytes);
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let counter = NEXT_FALLBACK.fetch_add(1, Ordering::Relaxed);
    let pid = u64::from(std::process::id());
    SpaceId::from_bytes((nanos ^ (pid << 32) ^ counter).to_be_bytes())
}

fn assert_code<T>(result: Result<T, CoreError>, code: ErrorCode, what: &str) {
    match result {
        Ok(_) => panic!("{what}: expected {code:?}, got Ok"),
        Err(error) => assert_eq!(error.code, code, "{what}: {}", error.message),
    }
}

async fn connect_ok(backend: &dyn SpaceBackend, id: SpaceId) {
    if let Err(error) = backend.connect(id).await {
        panic!("connect {id}: {} ({:?})", error.message, error.code);
    }
}

async fn create(backend: &dyn SpaceBackend, id: SpaceId) -> (SpaceRuntime, Vec<CreatePhase>) {
    let phases = Arc::new(Mutex::new(Vec::new()));
    let captured = phases.clone();
    let sink: ProgressSink = Arc::new(move |progress: CreateProgress| {
        if let Ok(mut phases) = captured.lock() {
            phases.push(progress.phase);
        }
    });
    let result = backend
        .create(
            CreateRequest {
                id,
                memory_mb: 1024,
            },
            sink,
        )
        .await;
    let runtime = result.unwrap_or_else(|e| panic!("create {id}: {} ({:?})", e.message, e.code));
    let recorded = match phases.lock() {
        Ok(phases) => phases.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    let ready_count = recorded
        .iter()
        .filter(|phase| **phase == CreatePhase::Ready)
        .count();
    assert_eq!(ready_count, 1, "create {id}: Ready must be sent once");
    assert_eq!(
        recorded.last(),
        Some(&CreatePhase::Ready),
        "create {id}: Ready must be last"
    );
    (runtime, recorded)
}

async fn power_of(backend: &dyn SpaceBackend, id: SpaceId) -> Option<Power> {
    let found = backend
        .list()
        .await
        .unwrap_or_else(|e| panic!("list: {} ({:?})", e.message, e.code));
    found
        .iter()
        .find(|space| space.runtime.name == id.container_name())
        .map(|space| space.runtime.power)
}

fn sink() -> ProgressSink {
    Arc::new(|_| {})
}

/// Checks every cell of the Space backend rules table against `backend`.
pub async fn check_all(backend: &dyn SpaceBackend) {
    let id = random_space_id();
    let absent = random_space_id();

    for (what, result) in [
        ("start absent", backend.start(absent).await),
        ("pause absent", backend.pause(absent).await),
        ("stop absent", backend.stop(absent).await),
        ("delete absent", backend.delete(absent).await),
        ("connect absent", backend.connect(absent).await.map(|_| ())),
    ] {
        assert_code(result, ErrorCode::SpaceNotFound, what);
    }

    let (created, phases) = create(backend, id).await;
    assert_eq!(created.runtime.name, id.container_name());
    assert_eq!(created.runtime.power, Power::Running);
    assert_eq!(created.memory_mb, 1024);
    assert!(
        phases.contains(&CreatePhase::Creating),
        "create {id}: phases {phases:?}"
    );
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    let found = backend.list().await.unwrap();
    let matching = found
        .iter()
        .filter(|space| space.runtime.name == id.container_name())
        .count();
    assert_eq!(matching, 1);
    assert!(live_spaces(&found).iter().any(|space| {
        space.id == id && space.power == Power::Running && space.memory_mb == 1024
    }));

    // running: start ok unchanged, connect ok, duplicate create refused.
    backend.start(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    connect_ok(backend, id).await;
    assert_code(
        backend
            .create(
                CreateRequest {
                    id,
                    memory_mb: 1024,
                },
                sink(),
            )
            .await,
        ErrorCode::InvalidInput,
        "create while running",
    );
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    connect_ok(backend, id).await;

    // pause running -> paused; pause paused ok unchanged; connect refused.
    backend.pause(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Paused));
    assert_code(
        backend.connect(id).await,
        ErrorCode::SpaceNotRunning,
        "connect paused",
    );
    backend.pause(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Paused));
    assert_code(
        backend
            .create(
                CreateRequest {
                    id,
                    memory_mb: 1024,
                },
                sink(),
            )
            .await,
        ErrorCode::InvalidInput,
        "create while paused",
    );
    assert_eq!(power_of(backend, id).await, Some(Power::Paused));

    // start paused -> running.
    backend.start(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Running));
    connect_ok(backend, id).await;

    // stop running -> stopped; list says stopped; stop stopped ok unchanged.
    backend.stop(id).await.unwrap();
    assert_eq!(power_of(backend, id).await, Some(Power::Stopped));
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
    assert_code(
        backend
            .create(
                CreateRequest {
                    id,
                    memory_mb: 1024,
                },
                sink(),
            )
            .await,
        ErrorCode::InvalidInput,
        "create while stopped",
    );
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
    for (what, result) in [
        ("start gone", backend.start(id).await),
        ("pause gone", backend.pause(id).await),
        ("stop gone", backend.stop(id).await),
        ("delete gone", backend.delete(id).await),
        ("connect gone", backend.connect(id).await.map(|_| ())),
    ] {
        assert_code(result, ErrorCode::SpaceNotFound, what);
    }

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
}
