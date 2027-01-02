//! In-memory Spaces and their state transitions for the fake backend.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use cua_spacesd_client::SpacesdClient;
use pasokon_core::{CoreError, ErrorCode, Power, Runtime, SpaceId};

use super::controls::{Call, Op};
use crate::backend::types::{SpaceLogs, SpaceRuntime};

#[derive(Default)]
pub(super) struct State {
    pub(super) total_mb: u64,
    pub(super) used_by_others_mb: u64,
    pub(super) spaces: Vec<SpaceEntry>,
    pub(super) creating: BTreeMap<SpaceId, bool>,
    pub(super) clients: BTreeMap<SpaceId, SpacesdClient>,
    pub(super) logs: BTreeMap<SpaceId, SpaceLogs>,
    pub(super) hold: Option<u64>,
    pub(super) next_hold: u64,
    pub(super) start_delay_ms: u64,
    pub(super) port_hold: Option<u64>,
    pub(super) next_port_hold: u64,
    pub(super) fail: BTreeMap<Op, VecDeque<CoreError>>,
    pub(super) panics: BTreeMap<Op, u32>,
    pub(super) calls: Vec<Call>,
    pub(super) host_port_calls: Vec<(SpaceId, Option<u16>)>,
}

pub(super) struct SpaceEntry {
    pub(super) runtime: Runtime,
    pub(super) memory_mb: u64,
    pub(super) host_port: Option<u16>,
}

impl SpaceEntry {
    pub(super) fn as_runtime(&self) -> SpaceRuntime {
        SpaceRuntime {
            runtime: self.runtime.clone(),
            memory_mb: self.memory_mb,
        }
    }
}

impl State {
    pub(super) fn lock_of(state: &Arc<Mutex<State>>) -> MutexGuard<'_, State> {
        match state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    pub(super) fn position(&self, name: &str) -> Result<usize, CoreError> {
        let indices: Vec<usize> = self
            .spaces
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| (entry.runtime.name == name).then_some(index))
            .collect();
        match indices.as_slice() {
            [] => Err(space_not_found()),
            [index] => Ok(*index),
            _ => Err(failed("More than one container has this name.")),
        }
    }

    pub(super) fn entry(&self, id: SpaceId) -> Result<&SpaceEntry, CoreError> {
        let index = self.position(&id.container_name())?;
        self.spaces.get(index).ok_or_else(space_not_found)
    }

    pub(super) fn entry_mut(&mut self, id: SpaceId) -> Result<&mut SpaceEntry, CoreError> {
        let index = self.position(&id.container_name())?;
        self.spaces.get_mut(index).ok_or_else(space_not_found)
    }

    pub(super) fn transition(
        &mut self,
        id: SpaceId,
        change: impl FnOnce(Power) -> Result<Power, CoreError>,
    ) -> Result<(), CoreError> {
        let entry = self.entry_mut(id)?;
        entry.runtime.power = change(entry.runtime.power)?;
        Ok(())
    }

    pub(super) fn begin_create(
        &mut self,
        id: SpaceId,
        name: &str,
    ) -> Result<Option<u64>, CoreError> {
        if self.creating.contains_key(&id) {
            return Err(invalid("This desktop is already being created."));
        }
        if self.spaces.iter().any(|entry| entry.runtime.name == name) {
            return Err(invalid("A Space with this id already exists."));
        }
        self.creating.insert(id, false);
        Ok(self.hold)
    }

    pub(super) fn show_creating(&mut self, id: SpaceId, memory_mb: u64) {
        let name = id.container_name();
        if self.spaces.iter().any(|entry| entry.runtime.name == name) {
            return;
        }
        self.spaces.push(SpaceEntry {
            runtime: Runtime {
                runtime_id: format!("fake-{id}"),
                name,
                power: Power::Stopped,
                created_at: Some(0),
            },
            memory_mb,
            host_port: None,
        });
    }

    pub(super) fn set_create_power(&mut self, id: SpaceId, power: Power) {
        let name = id.container_name();
        if let Ok(index) = self.position(&name)
            && let Some(entry) = self.spaces.get_mut(index)
        {
            entry.runtime.power = power;
        }
    }

    pub(super) fn check_cancel(&mut self, id: SpaceId) -> Result<(), CoreError> {
        if self.take_cancelled(id) {
            Err(cancelled())
        } else {
            self.creating.insert(id, false);
            Ok(())
        }
    }

    pub(super) fn finish_create(
        &mut self,
        id: SpaceId,
        runtime: Runtime,
        memory_mb: u64,
        client: SpacesdClient,
    ) -> Result<SpaceRuntime, CoreError> {
        if self.take_cancelled(id) {
            return Err(cancelled());
        }
        self.creating.remove(&id);
        self.clients.entry(id).or_insert(client);
        let name = id.container_name();
        if let Ok(index) = self.position(&name)
            && let Some(entry) = self.spaces.get_mut(index)
        {
            entry.runtime = runtime.clone();
            entry.memory_mb = memory_mb;
        } else {
            self.spaces.push(SpaceEntry {
                runtime: runtime.clone(),
                memory_mb,
                host_port: None,
            });
        }
        Ok(SpaceRuntime { runtime, memory_mb })
    }

    pub(super) fn take_cancelled(&mut self, id: SpaceId) -> bool {
        let cancelled = matches!(self.creating.get(&id), Some(true));
        if cancelled {
            self.creating.remove(&id);
        }
        cancelled
    }

    pub(super) fn abort_create(&mut self, id: SpaceId) {
        self.creating.remove(&id);
        let name = id.container_name();
        self.spaces.retain(|entry| entry.runtime.name != name);
    }
}

pub(super) struct FakeCreateGuard {
    state: Arc<Mutex<State>>,
    id: SpaceId,
    armed: bool,
}

impl FakeCreateGuard {
    pub(super) fn new(state: Arc<Mutex<State>>, id: SpaceId) -> Self {
        Self {
            state,
            id,
            armed: true,
        }
    }

    pub(super) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for FakeCreateGuard {
    fn drop(&mut self) {
        if self.armed {
            State::lock_of(&self.state).abort_create(self.id);
        }
    }
}

pub(super) fn failed(message: &str) -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, message)
}

pub(super) fn invalid(message: &str) -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, message)
}

pub(super) fn space_not_found() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")
}

pub(super) fn space_not_running() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotRunning, "The space is not running.")
}

pub(super) fn cancelled() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The create was cancelled.")
}
