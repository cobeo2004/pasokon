//! Workspace removal and workspace list synchronization.

use super::{Binding, SpaceId, State};

impl State {
    /// Marks a Space standalone after its bound workspace is removed.
    pub fn workspace_removed(&mut self, workspace_id: &str) -> Option<SpaceId> {
        for (id, record) in &mut self.spaces {
            let matches = record
                .binding
                .as_ref()
                .is_some_and(|binding| binding.workspace_id == workspace_id);
            if matches {
                let id = *id;
                if let Some(binding) = record.binding.take() {
                    record.removed_workspace = Some(binding.name);
                }
                return Some(id);
            }
        }
        None
    }

    /// Refreshes bound workspace names and paths and optionally removes missing bonds.
    pub fn sync_workspaces(&mut self, list: &[Binding], complete: bool) -> Vec<SpaceId> {
        let mut removed = Vec::new();
        for (id, record) in &mut self.spaces {
            let workspace_id = match &record.binding {
                Some(binding) => binding.workspace_id.clone(),
                None => continue,
            };
            if let Some(found) = list
                .iter()
                .find(|binding| binding.workspace_id == workspace_id)
            {
                if let Some(binding) = record.binding.as_mut() {
                    binding.name = found.name.clone();
                    binding.path = found.path.clone();
                }
            } else if complete {
                if let Some(binding) = record.binding.take() {
                    record.removed_workspace = Some(binding.name);
                }
                removed.push(*id);
            }
        }
        removed
    }
}
