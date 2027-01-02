//! Saved state loading, saving and record operations.

use super::{Backend, SpaceId, SpaceRecord};
use crate::shared::{CoreError, ErrorCode};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The current version of the saved state format.
pub const STATE_VERSION: u32 = 1;

/// All saved pasokon Spaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// The saved state format version.
    pub version: u32,
    /// Saved Spaces keyed by id.
    pub spaces: BTreeMap<SpaceId, SpaceRecord>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// Creates an empty state at the current version.
    pub fn new() -> Self {
        Self {
            version: STATE_VERSION,
            spaces: BTreeMap::new(),
        }
    }

    /// Loads state from JSON, rejecting bad JSON, versions or mismatched keys.
    pub fn load(json: &str) -> Result<Self, CoreError> {
        let state: Self = serde_json::from_str(json).map_err(|_| state_unreadable())?;
        if state.version != STATE_VERSION {
            return Err(state_unreadable());
        }
        let mut workspaces = BTreeSet::new();
        for (key, record) in &state.spaces {
            let bound_twice = record
                .binding
                .as_ref()
                .is_some_and(|binding| !workspaces.insert(binding.workspace_id.as_str()));
            let remote = record.backend == Backend::Remote;
            if key != &record.id || bound_twice || remote != record.remote_address.is_some() {
                return Err(state_unreadable());
            }
        }
        Ok(state)
    }

    /// Serializes the state to JSON.
    pub fn to_json(&self) -> Result<String, CoreError> {
        serde_json::to_string(self).map_err(|_| {
            CoreError::new(
                ErrorCode::BackendFailed,
                "The state file could not be written.",
            )
        })
    }

    /// Adds a Space after validating its name, id and workspace binding.
    pub fn add(&mut self, mut record: SpaceRecord) -> Result<(), CoreError> {
        let name = record.name.trim().to_string();
        let length = name.chars().count();
        if length == 0 || length > 80 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "Space name must be between 1 and 80 characters.",
            ));
        }
        if self.spaces.contains_key(&record.id) {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "A space with this id already exists.",
            ));
        }
        if let Some(address) = &record.remote_address {
            let taken = self.spaces.values().any(|space| {
                space
                    .remote_address
                    .as_ref()
                    .is_some_and(|other| other.expose() == address.expose())
            });
            if taken {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "This computer is already in pasokon.",
                ));
            }
        }
        if let Some(binding) = &record.binding {
            let bound = self.spaces.values().any(|space| {
                space
                    .binding
                    .as_ref()
                    .is_some_and(|other| other.workspace_id == binding.workspace_id)
            });
            if bound {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "A space already exists for this workspace.",
                ));
            }
        }
        record.name = name;
        self.spaces.insert(record.id, record);
        Ok(())
    }

    /// Clears the removed-workspace marker from a Space.
    pub fn keep(&mut self, id: SpaceId) -> Result<(), CoreError> {
        let record = self.spaces.get_mut(&id).ok_or_else(space_not_found)?;
        record.removed_workspace = None;
        Ok(())
    }

    /// Removes and returns a Space.
    pub fn remove(&mut self, id: SpaceId) -> Result<SpaceRecord, CoreError> {
        self.spaces.remove(&id).ok_or_else(space_not_found)
    }
}

pub(super) fn space_not_found() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")
}

fn state_unreadable() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The state file could not be read.",
    )
}
