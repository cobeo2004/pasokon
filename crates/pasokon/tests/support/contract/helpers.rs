use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use pasokon::backend::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceBackend, SpaceRuntime,
};
use pasokon_core::{CoreError, ErrorCode, Power, SpaceId};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

static NEXT_FALLBACK: AtomicU64 = AtomicU64::new(1);
pub(super) const MEMORY_MB: u64 = 1024;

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

pub(super) fn assert_code<T>(result: Result<T, CoreError>, code: ErrorCode, what: &str) {
    match result {
        Ok(_) => panic!("{what}: expected {code:?}, got Ok"),
        Err(error) => assert_eq!(error.code, code, "{what}: {}", error.message),
    }
}

pub(super) fn silent() -> ProgressSink {
    Arc::new(|_| {})
}

pub(super) fn progress_channel() -> (ProgressSink, UnboundedReceiver<CreatePhase>) {
    let (tx, rx) = unbounded_channel();
    let sink: ProgressSink = Arc::new(move |progress: CreateProgress| {
        let _ = tx.send(progress.phase);
    });
    (sink, rx)
}

pub(super) async fn connect_ok(backend: &dyn SpaceBackend, id: SpaceId) {
    if let Err(error) = backend.connect(id).await {
        panic!("connect {id}: {} ({:?})", error.message, error.code);
    }
}

pub(super) async fn find_space(backend: &dyn SpaceBackend, id: SpaceId) -> Option<SpaceRuntime> {
    backend
        .list()
        .await
        .unwrap_or_else(|e| panic!("list: {} ({:?})", e.message, e.code))
        .into_iter()
        .find(|space| space.runtime.name == id.container_name())
}

pub(super) async fn power_of(backend: &dyn SpaceBackend, id: SpaceId) -> Option<Power> {
    find_space(backend, id)
        .await
        .map(|space| space.runtime.power)
}

pub(super) async fn assert_absent_ops(backend: &dyn SpaceBackend, id: SpaceId) {
    for (what, result) in [
        ("start absent", backend.start(id).await),
        ("pause absent", backend.pause(id).await),
        ("stop absent", backend.stop(id).await),
        ("delete absent", backend.delete(id).await),
        ("connect absent", backend.connect(id).await.map(|_| ())),
        ("logs absent", backend.logs(id).await.map(|_| ())),
    ] {
        assert_code(result, ErrorCode::SpaceNotFound, what);
    }
}

pub(super) async fn assert_existing_create_refused(
    backend: &dyn SpaceBackend,
    id: SpaceId,
    what: &str,
) {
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

pub(super) fn finish_phases(phases: &[CreatePhase], id: SpaceId) {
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
