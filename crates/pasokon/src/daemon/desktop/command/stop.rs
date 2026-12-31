//! Shared command state, tags and killing by tag.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use cua_spacesd_client::{ProcessRef, SpacesdClient, pb};

pub(crate) const KILL_WAIT: Duration = Duration::from_millis(400);

static NEXT_TAG: AtomicU64 = AtomicU64::new(0);

pub(crate) struct KillTarget {
    client: SpacesdClient,
    tag: String,
}

pub(crate) struct Shared {
    wanted: bool,
    target: Option<KillTarget>,
}

pub(crate) type Handle = Arc<Mutex<Shared>>;

pub(crate) fn handle() -> Handle {
    Arc::new(Mutex::new(Shared {
        wanted: true,
        target: None,
    }))
}

fn lock(handle: &Handle) -> MutexGuard<'_, Shared> {
    match handle.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub(crate) fn publish(handle: &Handle, client: &SpacesdClient, tag: &str) -> bool {
    let mut guard = lock(handle);
    if guard.wanted {
        guard.target = Some(KillTarget {
            client: client.clone(),
            tag: tag.to_string(),
        });
    }
    guard.wanted
}

pub(crate) async fn kill_tag(client: &SpacesdClient, tag: &str) {
    let _ = tokio::time::timeout(
        KILL_WAIT,
        client.signal_group(ProcessRef::Tag(tag.to_string()), pb::Signal::Kill),
    )
    .await;
}

pub(crate) async fn stop(handle: &Handle) {
    let target = {
        let mut guard = lock(handle);
        guard.wanted = false;
        guard.target.take()
    };
    if let Some(target) = target {
        kill_tag(&target.client, &target.tag).await;
    }
}

pub(crate) fn new_tag() -> String {
    let random = getrandom::u64().unwrap_or_default();
    let count = NEXT_TAG.fetch_add(1, Ordering::Relaxed);
    format!("pasokon-exec-{random:016x}-{count:x}")
}
