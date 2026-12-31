//! One cua-spacesd connection per Space with its operation version.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use cua_spacesd_client::{Error as ClientError, SpacesdClient};
use pasokon_core::{CoreError, SpaceId};

use super::errors;
use crate::daemon::Hub;

/// Limits for every desktop request and for a normal call's final release.
#[derive(Clone, Copy)]
pub(crate) struct Timeouts {
    pub(crate) request: Duration,
    pub(crate) launch: Duration,
    pub(crate) transfer: Duration,
    pub(crate) release: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            request: Duration::from_secs(15),
            launch: Duration::from_secs(20),
            transfer: Duration::from_secs(60),
            release: Duration::from_secs(5),
        }
    }
}

struct Entry {
    version: u64,
    client: SpacesdClient,
    reset_needed: Arc<AtomicBool>,
}

/// Cached clients for every Space, replaced when the Space's power changes.
pub(crate) struct Connections {
    hub: Arc<Hub>,
    entries: Mutex<BTreeMap<SpaceId, Entry>>,
    turns: Mutex<BTreeMap<SpaceId, Arc<tokio::sync::Mutex<()>>>>,
    timeouts: Timeouts,
    #[cfg(feature = "testing")]
    fail_release: Arc<AtomicBool>,
}

impl Connections {
    pub(crate) fn new_with_timeouts(hub: Arc<Hub>, timeouts: Timeouts) -> Self {
        Self {
            hub,
            entries: Mutex::new(BTreeMap::new()),
            turns: Mutex::new(BTreeMap::new()),
            timeouts,
            #[cfg(feature = "testing")]
            fail_release: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) fn timeouts(&self) -> Timeouts {
        self.timeouts
    }

    pub(crate) async fn turn(&self, id: SpaceId) -> tokio::sync::OwnedMutexGuard<()> {
        let turn = {
            let mut turns = match self.turns.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            Arc::clone(
                turns
                    .entry(id)
                    .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
            )
        };
        turn.lock_owned().await
    }

    #[cfg(feature = "testing")]
    pub(crate) fn fail_next_release(&self) {
        self.fail_release.store(true, Ordering::SeqCst);
    }

    #[cfg(feature = "testing")]
    fn take_fail_release(&self) -> bool {
        self.fail_release.swap(false, Ordering::SeqCst)
    }

    pub(crate) async fn acquire(self: &Arc<Self>, id: SpaceId) -> Result<Connection, CoreError> {
        let version = self.hub.power_version(id);
        if let Some(entry) = self.cached(id, version) {
            return Ok(self.connection(id, entry));
        }
        let client = self.hub.connect(id).await?;
        let reset_needed = Arc::new(AtomicBool::new(true));
        let entry = (client.clone(), Arc::clone(&reset_needed));
        self.lock().insert(
            id,
            Entry {
                version,
                client,
                reset_needed,
            },
        );
        Ok(self.connection(id, entry))
    }

    fn connection(
        self: &Arc<Self>,
        id: SpaceId,
        (client, reset_needed): (SpacesdClient, Arc<AtomicBool>),
    ) -> Connection {
        Connection {
            client,
            reset_needed,
            connections: Arc::clone(self),
            id,
            timeouts: self.timeouts,
        }
    }

    fn cached(&self, id: SpaceId, version: u64) -> Option<(SpacesdClient, Arc<AtomicBool>)> {
        let entries = self.lock();
        match entries.get(&id) {
            Some(entry) if entry.version == version => {
                Some((entry.client.clone(), Arc::clone(&entry.reset_needed)))
            }
            _ => None,
        }
    }

    fn drop_entry(&self, id: SpaceId, failed: &Arc<AtomicBool>) {
        let mut entries = self.lock();
        if entries
            .get(&id)
            .is_some_and(|entry| Arc::ptr_eq(&entry.reset_needed, failed))
        {
            entries.remove(&id);
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<SpaceId, Entry>> {
        match self.entries.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// One acquisition of a Space's client, with reset state shared per connection.
#[derive(Clone)]
pub(crate) struct Connection {
    client: SpacesdClient,
    reset_needed: Arc<AtomicBool>,
    connections: Arc<Connections>,
    id: SpaceId,
    timeouts: Timeouts,
}

impl Connection {
    pub(crate) fn client(&self) -> &SpacesdClient {
        &self.client
    }

    pub(crate) fn timeouts(&self) -> Timeouts {
        self.timeouts
    }

    pub(crate) fn fail(&self, error: ClientError) -> CoreError {
        self.fail_with(error, errors::from_client)
    }

    pub(crate) fn fail_with(
        &self,
        error: ClientError,
        map: fn(&ClientError) -> CoreError,
    ) -> CoreError {
        if errors::drops_connection(&error) {
            self.connections.drop_entry(self.id, &self.reset_needed);
        }
        map(&error)
    }

    #[cfg(feature = "testing")]
    pub(crate) fn take_fail_release(&self) -> bool {
        self.connections.take_fail_release()
    }

    pub(crate) async fn request<T, F, Fut, E>(
        &self,
        limit: Duration,
        call: F,
    ) -> Result<T, CoreError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        E: Into<ClientError>,
    {
        self.request_with(limit, call, errors::from_client).await
    }

    pub(crate) async fn request_file<T, F, Fut, E>(
        &self,
        limit: Duration,
        call: F,
    ) -> Result<T, CoreError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        E: Into<ClientError>,
    {
        self.request_with(limit, call, errors::file_from_client)
            .await
    }

    async fn request_with<T, F, Fut, E>(
        &self,
        limit: Duration,
        call: F,
        map: fn(&ClientError) -> CoreError,
    ) -> Result<T, CoreError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        E: Into<ClientError>,
    {
        match tokio::time::timeout(limit, call()).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(self.fail_with(error.into(), map)),
            Err(_) => {
                self.connections.drop_entry(self.id, &self.reset_needed);
                Err(errors::timeout_error())
            }
        }
    }

    pub(crate) fn needs_reset(&self) -> bool {
        self.reset_needed.load(Ordering::SeqCst)
    }

    pub(crate) fn reset_done(&self) {
        self.reset_needed.store(false, Ordering::SeqCst);
    }

    pub(crate) fn require_reset(&self) {
        self.reset_needed.store(true, Ordering::SeqCst);
    }
}

pub(crate) struct AbortOnDrop(Option<tokio::task::AbortHandle>);

impl AbortOnDrop {
    pub(crate) fn new(handle: &tokio::task::JoinHandle<()>) -> Self {
        Self(Some(handle.abort_handle()))
    }

    pub(crate) fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}
