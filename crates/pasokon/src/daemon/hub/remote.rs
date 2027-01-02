//! Creating, equipping and refusing operations on remote computers.

use std::sync::Arc;

use cua_spacesd_client::SpacesdClient;
use pasokon_core::{
    Backend, Binding, CoreError, ErrorCode, Guest, Lease, Power, Private, Runtime, SpaceId,
    SpaceRecord, State,
};

use crate::backend::SpaceRuntime;
use crate::daemon::gate::cancel_calls_locked;
use crate::remote::{self, Entry, RemoteToken, Trouble, address};

use super::state::{Hub, Inner, ensure_open, touch_op_version};
use super::types::{space_not_found_error, space_not_running_error};

const NOT_REMOTE: &str = "This is not a remote computer.";
const CONTROLS_REFUSED: &str =
    "A remote computer cannot be paused, stopped, restarted or reset from here.";
const EXTERNAL_REFUSED: &str = "The browser view only works for computers on this Mac.";
const LOGS_REFUSED: &str = "A remote computer has no logs here.";

pub(crate) fn is_remote(record: &SpaceRecord) -> bool {
    record.backend == Backend::Remote
}

pub(crate) fn remote_runtime(id: SpaceId, now: u64) -> SpaceRuntime {
    SpaceRuntime {
        runtime: Runtime {
            runtime_id: format!("remote-{id}"),
            name: id.container_name(),
            power: Power::Running,
            created_at: Some(now),
        },
        memory_mb: 0,
    }
}

pub(crate) fn refuse_remote_control(inner: &Inner, id: SpaceId) -> Result<(), CoreError> {
    if inner.state.spaces.get(&id).is_some_and(is_remote) {
        return Err(refused(CONTROLS_REFUSED));
    }
    Ok(())
}

impl Hub {
    /// Checks and connects to a new remote computer, then saves it running.
    pub async fn create_remote(
        self: &Arc<Self>,
        name: &str,
        binding: Option<Binding>,
        url: &str,
        token: &str,
    ) -> Result<SpaceId, CoreError> {
        {
            let inner = self.lock();
            ensure_open(&inner)?;
        }
        let endpoint = address::parse(url)?;
        let token = RemoteToken::parse(token)?;
        let saved = address::saved(&endpoint);
        let now = self.now();
        {
            let inner = self.lock();
            let mut trial = inner.state.clone();
            let placeholder = placeholder_id(&trial);
            let record = record(
                placeholder,
                name,
                Guest::Linux,
                binding.clone(),
                now,
                saved.clone(),
            );
            trial.add(record)?;
        }
        let (guest, client) = remote::check_new(&endpoint, &token)
            .await
            .map_err(Trouble::error)?;
        let id = self.generate_id()?;
        let now = self.now();
        let record = record(id, name, guest, binding, now, saved);
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let previous = inner.state.clone();
        inner.state.add(record)?;
        self.commit(&mut inner, previous)?;
        self.remotes.insert(
            id,
            Entry {
                endpoint,
                token: Some(token),
                trouble: None,
                misses: 0,
                probe: Some(client),
            },
        );
        inner.runtime.insert(id, remote_runtime(id, now));
        drop(inner);
        self.bump();
        Ok(id)
    }

    /// Sets or clears a remote computer's token, starting a check for a new one.
    pub async fn set_remote_token(
        self: &Arc<Self>,
        id: SpaceId,
        token: Option<&str>,
    ) -> Result<(), CoreError> {
        let parsed = match token {
            Some(text) => Some(RemoteToken::parse(text)?),
            None => None,
        };
        let mut inner = self.lock();
        ensure_open(&inner)?;
        match inner.state.spaces.get(&id) {
            Some(record) if is_remote(record) => {}
            Some(_) => return Err(refused(NOT_REMOTE)),
            None => return Err(space_not_found_error()),
        }
        self.remotes.set_token(id, parsed.clone());
        if parsed.is_none() {
            inner.runtime.remove(&id);
            cancel_calls_locked(&mut inner, id, &space_not_running_error());
        }
        touch_op_version(&mut inner, id);
        drop(inner);
        self.bump();
        if parsed.is_some() {
            let hub = Arc::clone(self);
            tokio::spawn(async move {
                hub.check_remote(id).await;
            });
        }
        Ok(())
    }

    pub(crate) fn refuse_remote_external(&self, id: SpaceId) -> Result<(), CoreError> {
        let inner = self.lock();
        if inner.state.spaces.get(&id).is_some_and(is_remote) {
            return Err(refused(EXTERNAL_REFUSED));
        }
        Ok(())
    }

    pub(crate) async fn connect_remote(&self, id: SpaceId) -> Result<SpacesdClient, CoreError> {
        let Some((endpoint, token)) = self.remotes.connection(id) else {
            return Err(Trouble::TokenMissing.error());
        };
        let Some(token) = token else {
            return Err(Trouble::TokenMissing.error());
        };
        remote::connect(&endpoint, &token)
            .await
            .map_err(Trouble::error)
    }
}

pub(crate) fn refuse_remote_logs(inner: &Inner, id: SpaceId) -> Result<(), CoreError> {
    if inner.state.spaces.get(&id).is_some_and(is_remote) {
        return Err(refused(LOGS_REFUSED));
    }
    Ok(())
}

fn record(
    id: SpaceId,
    name: &str,
    guest: Guest,
    binding: Option<Binding>,
    now: u64,
    saved: String,
) -> SpaceRecord {
    SpaceRecord {
        id,
        name: name.to_string(),
        backend: Backend::Remote,
        guest,
        paused_by_person: false,
        binding,
        removed_workspace: None,
        lease: Lease::new(now),
        created_at: now,
        last_active_at: now,
        remote_address: Some(Private::new(saved)),
        synced: None,
    }
}

fn placeholder_id(state: &State) -> SpaceId {
    let mut value = 0u64;
    loop {
        let id = SpaceId::from_bytes(value.to_be_bytes());
        if !state.spaces.contains_key(&id) {
            return id;
        }
        value = value.wrapping_add(1);
    }
}

fn refused(message: &'static str) -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, message)
}
