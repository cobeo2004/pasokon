//! Resource limits, Space power states, the start gate and file size checks.

use crate::error::{CoreError, ErrorCode};
use crate::registry::SpaceId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Docker memory, in MB, that a start leaves free on top of the Space memory.
pub const RESERVE_MB: u64 = 512;

/// User-configurable limits for Spaces and file transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// The maximum number of Spaces running at once.
    pub max_running: u32,
    /// Memory per Docker desktop, in MB.
    pub memory_mb: u64,
    /// Minutes without activity before a Space is paused.
    pub idle_suspend_minutes: u32,
    /// Default takeover request timeout, in seconds.
    pub takeover_timeout_s: u32,
    /// How long an agent waits for a person, in seconds.
    pub human_wait_s: u32,
    /// Maximum file transfer size, in bytes.
    pub max_file_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_running: 3,
            memory_mb: 2048,
            idle_suspend_minutes: 30,
            takeover_timeout_s: 900,
            human_wait_s: 10,
            max_file_bytes: 10_485_760,
        }
    }
}

impl Limits {
    /// Checks that every limit is inside its allowed range.
    pub fn validate(&self) -> Result<(), CoreError> {
        ensure_range("max_running", u64::from(self.max_running), 1, 10)?;
        ensure_range("memory_mb", self.memory_mb, 1024, 16_384)?;
        ensure_range(
            "idle_suspend_minutes",
            u64::from(self.idle_suspend_minutes),
            1,
            1440,
        )?;
        ensure_range(
            "takeover_timeout_s",
            u64::from(self.takeover_timeout_s),
            1,
            3600,
        )?;
        ensure_range("human_wait_s", u64::from(self.human_wait_s), 0, 60)?;
        ensure_range("max_file_bytes", self.max_file_bytes, 1, 104_857_600)?;
        Ok(())
    }
}

fn ensure_range(field: &str, value: u64, min: u64, max: u64) -> Result<(), CoreError> {
    if value < min || value > max {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            format!("{field} must be between {min} and {max}."),
        ));
    }
    Ok(())
}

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
                    .filter(|(reserved_id, _)| !active.contains_key(reserved_id))
                    .fold(0u64, |sum, (_, memory)| sum.saturating_add(*memory));
                let free = docker
                    .total_mb
                    .saturating_sub(docker.used_by_others_mb)
                    .saturating_sub(our_memory)
                    .saturating_sub(reserved_memory);
                let needed = limits.memory_mb.saturating_add(RESERVE_MB);
                if free < needed {
                    return Err(CoreError::new(
                        ErrorCode::NotEnoughMemory,
                        format!("Need {needed} MB of memory but only {free} MB is free."),
                    ));
                }
            }
            limits.memory_mb
        };
        self.reserved.insert(id, reserved_mb);
        Ok(())
    }

    /// Releases a reservation, doing nothing when the Space was not reserved.
    pub fn release(&mut self, id: SpaceId) {
        self.reserved.remove(&id);
    }
}

/// Checks that a file transfer is within the configured byte limit.
pub fn check_file_size(bytes: u64, limits: &Limits) -> Result<(), CoreError> {
    if bytes > limits.max_file_bytes {
        Err(CoreError::new(
            ErrorCode::FileTooLarge,
            "The file is too large.",
        ))
    } else {
        Ok(())
    }
}
