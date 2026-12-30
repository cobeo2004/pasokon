//! The contract every Space backend must pass.

use std::future::Future;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Waker};
use std::time::{SystemTime, UNIX_EPOCH};

use pasokon::backend::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceBackend, SpaceRuntime,
    live_spaces,
};
use pasokon_core::{CoreError, ErrorCode, Power, SpaceId};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

static NEXT_FALLBACK: AtomicU64 = AtomicU64::new(1);
const MEMORY_MB: u64 = 1024;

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

fn silent() -> ProgressSink {
    Arc::new(|_| {})
}

fn progress_channel() -> (ProgressSink, UnboundedReceiver<CreatePhase>) {
    let (tx, rx) = unbounded_channel();
    let sink: ProgressSink = Arc::new(move |progress: CreateProgress| {
        let _ = tx.send(progress.phase);
    });
    (sink, rx)
}

async fn connect_ok(backend: &dyn SpaceBackend, id: SpaceId) {
    if let Err(error) = backend.connect(id).await {
        panic!("connect {id}: {} ({:?})", error.message, error.code);
    }
}

async fn find_space(backend: &dyn SpaceBackend, id: SpaceId) -> Option<SpaceRuntime> {
    backend
        .list()
        .await
        .unwrap_or_else(|e| panic!("list: {} ({:?})", e.message, e.code))
        .into_iter()
        .find(|space| space.runtime.name == id.container_name())
}

async fn power_of(backend: &dyn SpaceBackend, id: SpaceId) -> Option<Power> {
    find_space(backend, id)
        .await
        .map(|space| space.runtime.power)
}

async fn assert_absent_ops(backend: &dyn SpaceBackend, id: SpaceId) {
    for (what, result) in [
        ("start absent", backend.start(id).await),
        ("pause absent", backend.pause(id).await),
        ("stop absent", backend.stop(id).await),
        ("delete absent", backend.delete(id).await),
        ("connect absent", backend.connect(id).await.map(|_| ())),
    ] {
        assert_code(result, ErrorCode::SpaceNotFound, what);
    }
}

async fn assert_existing_create_refused(backend: &dyn SpaceBackend, id: SpaceId, what: &str) {
    let error = backend
        .create(
            CreateRequest {
                id,
                memory_mb: MEMORY_MB,
            },
            silent(),
        )
        .await
        .expect_err(what);
    assert_eq!(error.code, ErrorCode::InvalidInput, "{what}");
    assert_eq!(
        error.message, "A Space with this id already exists.",
        "{what}"
    );
}

fn finish_phases(phases: &[CreatePhase], id: SpaceId) {
    let ready_count = phases
        .iter()
        .filter(|phase| **phase == CreatePhase::Ready)
        .count();
    assert_eq!(ready_count, 1, "create {id}: Ready must be sent once");
    assert_eq!(
        phases.last(),
        Some(&CreatePhase::Ready),
        "create {id}: Ready must be last"
    );
}

async fn create(backend: &dyn SpaceBackend, id: SpaceId) -> SpaceRuntime {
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
                memory_mb: MEMORY_MB,
            },
            sink,
        )
        .await;
    let runtime = result.unwrap_or_else(|e| panic!("create {id}: {} ({:?})", e.message, e.code));
    let recorded = match phases.lock() {
        Ok(phases) => phases.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    finish_phases(&recorded, id);
    runtime
}

async fn create_observed(
    backend: &dyn SpaceBackend,
    id: SpaceId,
) -> (SpaceRuntime, Vec<CreatePhase>) {
    let (sink, mut rx) = progress_channel();
    let mut future = Box::pin(backend.create(
        CreateRequest {
            id,
            memory_mb: MEMORY_MB,
        },
        sink,
    ));
    let mut phases = Vec::new();
    let mut rx_open = true;
    let mut checked = false;
    let result = loop {
        tokio::select! {
            biased;
            phase = rx.recv(), if rx_open => match phase {
                Some(phase) => {
                    phases.push(phase);
                    if phase == CreatePhase::Creating && !checked {
                        checked = true;
                        let listed = backend.list().await.unwrap();
                        let matching: Vec<_> = listed
                            .iter()
                            .filter(|space| space.runtime.name == id.container_name())
                            .collect();
                        assert!(matching.len() <= 1, "create {id}: more than one list entry");
                        for space in matching {
                            assert_eq!(space.memory_mb, MEMORY_MB, "create {id}: listed memory");
                        }
                        let error = backend
                            .create(CreateRequest { id, memory_mb: MEMORY_MB }, silent())
                            .await
                            .expect_err("second create during create must fail");
                        assert_eq!(error.code, ErrorCode::InvalidInput);
                        assert_eq!(error.message, "This desktop is already being created.");
                    }
                }
                None => rx_open = false,
            },
            result = &mut future => break result,
        }
    };
    while let Ok(phase) = rx.try_recv() {
        phases.push(phase);
    }
    assert!(checked, "create {id}: Creating phase was not reported");
    let runtime = result.unwrap_or_else(|e| panic!("create {id}: {} ({:?})", e.message, e.code));
    finish_phases(&phases, id);
    (runtime, phases)
}

async fn assert_cancelled(
    backend: &dyn SpaceBackend,
    id: SpaceId,
    result: Result<SpaceRuntime, CoreError>,
) {
    let error = result.expect_err("cancelled create must fail");
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The create was cancelled.");
    assert!(
        find_space(backend, id).await.is_none(),
        "cancelled create must leave no list entry"
    );
}

async fn cancel_at_start(backend: &dyn SpaceBackend, id: SpaceId) {
    let mut future = Box::pin(backend.create(
        CreateRequest {
            id,
            memory_mb: MEMORY_MB,
        },
        silent(),
    ));
    let first = {
        let mut context = Context::from_waker(Waker::noop());
        future.as_mut().poll(&mut context)
    };
    assert!(
        first.is_pending(),
        "create {id} finished before it could be cancelled"
    );
    backend.cancel_create(id).await.unwrap();
    let result = future.await;
    assert_cancelled(backend, id, result).await;
}

async fn cancel_at_connecting(backend: &dyn SpaceBackend, id: SpaceId) {
    let (sink, mut rx) = progress_channel();
    let mut future = Box::pin(backend.create(
        CreateRequest {
            id,
            memory_mb: MEMORY_MB,
        },
        sink,
    ));
    let mut rx_open = true;
    let mut saw_connecting = false;
    let mut done = None;
    while done.is_none() {
        tokio::select! {
            biased;
            phase = rx.recv(), if rx_open => match phase {
                Some(CreatePhase::Connecting) => {
                    saw_connecting = true;
                    backend.cancel_create(id).await.unwrap();
                }
                Some(_) => {}
                None => rx_open = false,
            },
            result = &mut future => done = Some(result),
        }
    }
    assert!(
        saw_connecting,
        "create {id}: Connecting phase was not reported"
    );
    let result = done.unwrap_or_else(|| panic!("create {id}: no result"));
    assert_cancelled(backend, id, result).await;
}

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
