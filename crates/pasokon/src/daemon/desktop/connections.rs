//! One cua-spacesd connection per Space with its operation version.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use cua_spacesd_client::{Error as ClientError, SpacesdClient};
use pasokon_core::{AgentRef, CallKind, CoreError, SpaceId};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::errors;
use crate::daemon::Hub;

struct Entry {
    version: u64,
    client: SpacesdClient,
    reset_needed: Arc<AtomicBool>,
}

/// Cached clients for every Space, replaced when the Space's power changes.
pub(crate) struct Connections {
    hub: Arc<Hub>,
    entries: Mutex<BTreeMap<SpaceId, Entry>>,
}

impl Connections {
    pub(crate) fn new(hub: Arc<Hub>) -> Self {
        Self {
            hub,
            entries: Mutex::new(BTreeMap::new()),
        }
    }

    pub(crate) async fn acquire(
        self: &Arc<Self>,
        id: SpaceId,
    ) -> Result<Connection, CoreError> {
        let version = self.hub.power_version(id);
        if let Some(entry) = self.cached(id, version) {
            return Ok(self.connection(id, version, entry));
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
        Ok(self.connection(id, version, entry))
    }

    fn connection(
        self: &Arc<Self>,
        id: SpaceId,
        version: u64,
        (client, reset_needed): (SpacesdClient, Arc<AtomicBool>),
    ) -> Connection {
        Connection {
            client,
            reset_needed,
            connections: Arc::clone(self),
            id,
            version,
        }
    }

    fn cached(&self, id: SpaceId, version: u64) -> Option<(SpacesdClient, Arc<AtomicBool>)> {
        let entries = self.lock_ref();
        match entries.get(&id) {
            Some(entry) if entry.version == version => {
                Some((entry.client.clone(), Arc::clone(&entry.reset_needed)))
            }
            _ => None,
        }
    }

    fn drop_entry(&self, id: SpaceId, version: u64) {
        let mut entries = self.lock();
        if entries.get(&id).is_some_and(|entry| entry.version == version) {
            entries.remove(&id);
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<SpaceId, Entry>> {
        match self.entries.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn lock_ref(&self) -> MutexGuard<'_, BTreeMap<SpaceId, Entry>> {
        self.lock()
    }
}

/// One acquisition of a Space's client, with reset state shared per connection.
#[derive(Clone)]
pub(crate) struct Connection {
    client: SpacesdClient,
    reset_needed: Arc<AtomicBool>,
    connections: Arc<Connections>,
    id: SpaceId,
    version: u64,
}

impl Connection {
    pub(crate) fn client(&self) -> &SpacesdClient {
        &self.client
    }

    pub(crate) fn fail(&self, error: ClientError) -> CoreError {
        if errors::drops_connection(&error) {
            self.connections.drop_entry(self.id, self.version);
        }
        errors::from_client(&error)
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

/// How the request names its Space.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpaceSpec {
    #[serde(default)]
    pub(crate) id: Option<String>,
    #[serde(default)]
    pub(crate) env: Option<String>,
    #[serde(default)]
    pub(crate) cwd: Option<String>,
}

/// Per-call context shared by agent tool handlers.
pub(crate) struct Call {
    pub(crate) hub: Arc<Hub>,
    pub(crate) connections: Arc<Connections>,
    pub(crate) agent: AgentRef,
    pub(crate) caller_gone: CancellationToken,
}

impl Call {
    pub(crate) async fn read<T, F, Fut>(&self, id: SpaceId, work: F) -> Result<T, CoreError>
    where
        F: FnOnce(Connection) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
    {
        let hub = Arc::clone(&self.hub);
        let connections = Arc::clone(&self.connections);
        let agent = self.agent.clone();
        hub.run_call(id, agent, CallKind::Read, move |_ctx| async move {
            let connection = connections.acquire(id).await?;
            work(connection).await
        })
        .await
    }

    pub(crate) async fn change<T, F, Fut>(&self, id: SpaceId, work: F) -> Result<T, CoreError>
    where
        F: FnOnce(Connection) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
    {
        let hub = Arc::clone(&self.hub);
        let connections = Arc::clone(&self.connections);
        let agent = self.agent.clone();
        hub.run_call(id, agent, CallKind::Change, move |_ctx| async move {
            let connection = connections.acquire(id).await?;
            work(connection).await
        })
        .await
    }
}

pub(crate) fn parse_args<T: DeserializeOwned>(value: Value) -> Result<T, CoreError> {
    serde_json::from_value(value).map_err(|_| errors::invalid_input())
}

pub(crate) async fn resolve_space(
    call: &Call,
    spec: &SpaceSpec,
) -> Result<SpaceId, CoreError> {
    let cwd = match spec.cwd.as_deref() {
        Some(path) => {
            if !Path::new(path).is_absolute() {
                return Err(errors::invalid_input());
            }
            Some(crate::daemon::server::paths::resolve(path.to_string()).await)
        }
        None => None,
    };
    call.hub
        .resolve(spec.id.as_deref(), spec.env.as_deref(), cwd.as_deref())
}
