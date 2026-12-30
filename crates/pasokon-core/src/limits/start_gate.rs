//! Space power states and the start gate that reserves places and memory.

use super::Limits;
use crate::registry::SpaceId;
use crate::shared::{CoreError, ErrorCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Docker memory, in MB, that a start leaves free on top of the Space memory.
pub const RESERVE_MB: u64 = 512;

/// The power state of a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    /// The Space is running.
    Running,
    /// The Space is paused and still holds memory.
    Paused,
    /// The Space is stopped and holds no memory.
    Stopped,
}

/// A Space as currently known to a backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveSpace {
    /// The Space id.
    pub id: SpaceId,
    /// The current power state.
    pub power: Power,
    /// Memory assigned to the Space, in MB.
    pub memory_mb: u64,
}

/// Docker memory totals, in MB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerMemory {
    /// Total Docker memory, in MB.
    pub total_mb: u64,
    /// Memory used by containers that are not pasokon Spaces, in MB.
    pub used_by_others_mb: u64,
}

/// Reserves memory and running places for starts that are in progress.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartGate {
    reserved: BTreeMap<SpaceId, u64>,
}

impl StartGate {
    /// Creates an empty start gate.
    pub fn new() -> Self {
        Self {
            reserved: BTreeMap::new(),
        }
    }

    /// Reserves a start for a Space after checking running and memory limits.
    /// Read `live` under the same lock as this call.
    pub fn reserve(
        &mut self,
        id: SpaceId,
        live: &[LiveSpace],
        docker: Option<DockerMemory>,
        limits: &Limits,
    ) -> Result<(), CoreError> {
        if self.reserved.contains_key(&id) {
            return Err(CoreError::new(
                ErrorCode::SpaceBusy,
                "A start is already in progress for this space.",
            ));
        }
        let id_running = live
            .iter()
            .any(|space| space.id == id && space.power == Power::Running);
        if id_running {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "The space is already running.",
            ));
        }
        let id_paused = live
            .iter()
            .any(|space| space.id == id && space.power == Power::Paused);
        let mut running_ids = std::collections::BTreeSet::new();
        for space in live {
            if space.power == Power::Running {
                running_ids.insert(space.id);
            }
        }
        for reserved_id in self.reserved.keys() {
            running_ids.insert(*reserved_id);
        }
        if (running_ids.len() as u64) >= u64::from(limits.max_running) {
            return Err(CoreError::new(
                ErrorCode::SpaceLimitReached,
                format!("At most {} spaces can run at once.", limits.max_running),
            ));
        }
        let own_mb = live
            .iter()
            .find(|space| space.id == id)
            .map_or(limits.memory_mb, |space| space.memory_mb);
        let reserved_mb = if id_paused {
            0
        } else {
            if let Some(docker) = docker {
                let mut active = BTreeMap::new();
                for space in live {
                    if matches!(space.power, Power::Running | Power::Paused) {
                        active.entry(space.id).or_insert(space.memory_mb);
                    }
                }
                let our_memory = active
                    .values()
                    .fold(0u64, |sum, memory| sum.saturating_add(*memory));
                let reserved_memory = self
                    .reserved
                    .iter()
                    .map(|(reserved_id, memory)| {
                        // A reset may come back larger than what still runs.
                        memory.saturating_sub(active.get(reserved_id).copied().unwrap_or(0))
                    })
                    .fold(0u64, u64::saturating_add);
                let free = docker
                    .total_mb
                    .saturating_sub(docker.used_by_others_mb)
                    .saturating_sub(our_memory)
                    .saturating_sub(reserved_memory);
                let needed = own_mb.saturating_add(RESERVE_MB);
                if free < needed {
                    return Err(CoreError::new(
                        ErrorCode::NotEnoughMemory,
                        format!("Need {needed} MB of memory but only {free} MB is free."),
                    ));
                }
            }
            own_mb
        };
        self.reserved.insert(id, reserved_mb);
        Ok(())
    }

    /// Releases a reservation, doing nothing when the Space was not reserved.
    pub fn release(&mut self, id: SpaceId) {
        self.reserved.remove(&id);
    }
}
