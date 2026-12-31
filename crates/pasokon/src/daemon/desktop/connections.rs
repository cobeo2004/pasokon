//! One cua-spacesd connection per Space with its operation version.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
#[cfg(feature = "testing")]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon_core::{CoreError, SpaceId};

use crate::daemon::Hub;

use super::input::held::HeldRecord;
use super::person::hands::PersonHands;
use super::viewer::ViewerRegistry;
use crate::daemon::external::ExternalViewers;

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
    people: Mutex<BTreeMap<SpaceId, Arc<tokio::sync::Mutex<PersonHands>>>>,
    held: HeldRecord,
    viewers: Arc<ViewerRegistry>,
    external: Arc<ExternalViewers>,
    timeouts: Timeouts,
    #[cfg(feature = "testing")]
    fail_release: Arc<AtomicBool>,
}

impl Connections {
    pub(crate) fn new_with_timeouts(hub: Arc<Hub>, timeouts: Timeouts) -> Arc<Self> {
        Arc::new_cyclic(|weak| Self {
            hub,
            entries: Mutex::new(BTreeMap::new()),
            turns: Mutex::new(BTreeMap::new()),
            people: Mutex::new(BTreeMap::new()),
            held: HeldRecord::new(),
            viewers: Arc::new(ViewerRegistry::new()),
            external: Arc::new(ExternalViewers::new(weak.clone())),
            timeouts,
            #[cfg(feature = "testing")]
            fail_release: Arc::new(AtomicBool::new(false)),
        })
    }

    pub(crate) fn timeouts(&self) -> Timeouts {
        self.timeouts
    }

    pub(crate) fn viewers(&self) -> Arc<ViewerRegistry> {
        Arc::clone(&self.viewers)
    }

    pub(crate) fn external(&self) -> Arc<ExternalViewers> {
        Arc::clone(&self.external)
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

    pub(crate) fn try_turn(&self, id: SpaceId) -> Option<tokio::sync::OwnedMutexGuard<()>> {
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
        turn.try_lock_owned().ok()
    }

    pub(crate) fn person(&self, id: SpaceId) -> Arc<tokio::sync::Mutex<PersonHands>> {
        let mut people = match self.people.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        Arc::clone(
            people
                .entry(id)
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(PersonHands::new()))),
        )
    }

    pub(crate) fn held(&self) -> &HeldRecord {
        &self.held
    }

    pub(crate) fn require_reset(&self, id: SpaceId) {
        if let Some(entry) = self.lock().get(&id) {
            entry
                .reset_needed
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    pub(crate) fn cached_connection(self: &Arc<Self>, id: SpaceId) -> Option<Connection> {
        let version = self.hub.power_version(id);
        let entry = self.cached(id, version)?;
        Some(self.connection(id, entry))
    }

    #[cfg(feature = "testing")]
    pub(crate) fn fail_next_release(&self) {
        self.fail_release.store(true, Ordering::SeqCst);
    }

    #[cfg(feature = "testing")]
    pub(super) fn take_fail_release(&self) -> bool {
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
        Connection::new(client, reset_needed, Arc::clone(self), id, self.timeouts)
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

    pub(super) fn drop_entry(&self, id: SpaceId, failed: &Arc<AtomicBool>) {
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

pub(crate) use super::abort::AbortOnDrop;
pub(crate) use super::connection::Connection;
