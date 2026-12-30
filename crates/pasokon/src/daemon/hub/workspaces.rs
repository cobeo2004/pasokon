//! Workspace synchronization, removal, keep and rename.

use pasokon_core::{Binding, CoreError, ErrorCode, SpaceId};

use super::state::{Hub, ensure_open};
use super::types::space_not_found_error;

impl Hub {
    /// Refreshes bound workspace details and optionally marks missing bindings removed.
    pub fn sync_workspaces(
        &self,
        list: &[Binding],
        complete: bool,
    ) -> Result<Vec<SpaceId>, CoreError> {
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let previous = inner.state.clone();
        let removed = inner.state.sync_workspaces(list, complete);
        if inner.state != previous {
            self.commit(&mut inner, previous)?;
            drop(inner);
            self.bump();
        }
        Ok(removed)
    }

    /// Marks the Space bound to a removed workspace as standalone.
    pub fn workspace_removed(&self, workspace_id: &str) -> Result<Option<SpaceId>, CoreError> {
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let previous = inner.state.clone();
        let removed = inner.state.workspace_removed(workspace_id);
        if removed.is_some() {
            self.commit(&mut inner, previous)?;
            drop(inner);
            self.bump();
        }
        Ok(removed)
    }

    /// Clears the removed-workspace marker from a Space.
    pub fn keep(&self, id: SpaceId) -> Result<(), CoreError> {
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let had_marker = match inner.state.spaces.get(&id) {
            Some(record) => record.removed_workspace.is_some(),
            None => return Err(space_not_found_error()),
        };
        if !had_marker {
            inner.state.keep(id)?;
            return Ok(());
        }
        let previous = inner.state.clone();
        inner.state.keep(id)?;
        self.commit(&mut inner, previous)?;
        drop(inner);
        self.bump();
        Ok(())
    }

    /// Renames a Space using the same name rule as creating one.
    pub fn rename(&self, id: SpaceId, name: &str) -> Result<(), CoreError> {
        let trimmed = name.trim();
        let length = trimmed.chars().count();
        if length == 0 || length > 80 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "Space name must be between 1 and 80 characters.",
            ));
        }
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let unchanged = match inner.state.spaces.get(&id) {
            Some(record) => record.name == trimmed,
            None => return Err(space_not_found_error()),
        };
        if unchanged {
            return Ok(());
        }
        let previous = inner.state.clone();
        match inner.state.spaces.get_mut(&id) {
            Some(record) => record.name = trimmed.to_string(),
            None => return Err(space_not_found_error()),
        }
        self.commit(&mut inner, previous)?;
        drop(inner);
        self.bump();
        Ok(())
    }
}
