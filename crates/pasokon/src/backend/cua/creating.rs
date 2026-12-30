//! Creates in progress for the Docker backend, keyed by Space id.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use cua_sdk::{CuaError, SpaceCreateResult, Spaces};
use pasokon_core::{CoreError, ErrorCode, SpaceId};
use tokio::sync::watch;

use super::errors::create_cancelled;

/// Tracks creates in progress so cancellation can reach the whole create.
#[derive(Clone, Default)]
pub struct Creating {
    inner: Arc<Mutex<BTreeMap<SpaceId, watch::Sender<bool>>>>,
}

/// Keeps a Space id entered while its create runs; dropping it frees the id.
pub struct CreatingGuard {
    inner: Arc<Mutex<BTreeMap<SpaceId, watch::Sender<bool>>>>,
    id: SpaceId,
    sender: watch::Sender<bool>,
}

impl Drop for CreatingGuard {
    fn drop(&mut self) {
        let mut map = lock(&self.inner);
        let owned = map
            .get(&self.id)
            .is_some_and(|current| current.same_channel(&self.sender));
        if owned {
            map.remove(&self.id);
        }
    }
}

impl Creating {
    /// Enters a create for `id`, refusing a second one for the same id.
    pub fn enter(&self, id: SpaceId) -> Result<(CreatingGuard, watch::Receiver<bool>), CoreError> {
        let mut map = lock(&self.inner);
        if map.contains_key(&id) {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "This desktop is already being created.",
            ));
        }
        let (sender, receiver) = watch::channel(false);
        map.insert(id, sender.clone());
        drop(map);
        Ok((
            CreatingGuard {
                inner: self.inner.clone(),
                id,
                sender,
            },
            receiver,
        ))
    }

    /// Marks a create as cancelled; it is ok when nothing is being created.
    pub fn cancel(&self, id: SpaceId) {
        let map = lock(&self.inner);
        if let Some(sender) = map.get(&id) {
            let _ = sender.send_replace(true);
        }
    }

    /// Takes `id` out only when cancellation was not requested.
    pub fn finish_if_not_cancelled(&self, id: SpaceId, cancelled: &watch::Receiver<bool>) -> bool {
        let mut map = lock(&self.inner);
        if *cancelled.borrow() {
            return false;
        }
        map.remove(&id);
        true
    }
}

pub(crate) async fn wait_cancelled(receiver: &mut watch::Receiver<bool>) {
    let _ = receiver.wait_for(|asked| *asked).await;
}

pub(crate) async fn cancel_or<F, T>(
    receiver: &mut watch::Receiver<bool>,
    future: F,
) -> Result<T, CoreError>
where
    F: Future<Output = Result<T, CoreError>>,
{
    tokio::select! {
        biased;
        _ = wait_cancelled(receiver) => Err(create_cancelled()),
        result = future => result,
    }
}

pub(crate) async fn race_create<F>(
    spaces: &Spaces,
    name: &str,
    receiver: &mut watch::Receiver<bool>,
    mut create: Pin<&mut F>,
) -> Result<SpaceCreateResult, CuaError>
where
    F: Future<Output = Result<SpaceCreateResult, CuaError>>,
{
    tokio::select! {
        biased;
        _ = wait_cancelled(receiver) => {
            cancel_until_done(
                create,
                || {
                    let name = name.to_string();
                    async move {
                        let _ = spaces.cancel_create(name).await;
                    }
                },
                Duration::from_millis(250),
            )
            .await
        }
        result = create.as_mut() => result,
    }
}

/// Calls `cancel` every `retry` until `create` finishes, and returns its output.
pub async fn cancel_until_done<F, C, Fut>(
    mut create: Pin<&mut F>,
    mut cancel: C,
    retry: Duration,
) -> F::Output
where
    F: Future,
    C: FnMut() -> Fut,
    Fut: Future<Output = ()>,
{
    loop {
        cancel().await;
        tokio::select! {
            biased;
            result = create.as_mut() => return result,
            _ = tokio::time::sleep(retry) => {}
        }
    }
}

fn lock(
    map: &Arc<Mutex<BTreeMap<SpaceId, watch::Sender<bool>>>>,
) -> MutexGuard<'_, BTreeMap<SpaceId, watch::Sender<bool>>> {
    match map.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
