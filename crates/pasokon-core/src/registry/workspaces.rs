//! Workspace removal and workspace list synchronization.

use std::collections::BTreeMap;

use super::{Binding, SpaceId, SpaceRecord, State};

fn identity_replacement<'a>(
    current: &Binding,
    list: &'a [Binding],
    spaces: &BTreeMap<SpaceId, SpaceRecord>,
) -> Option<&'a Binding> {
    let (_, path) = current.workspace_id.split_once("::")?;
    if current.workspace_id.starts_with("identity:") || path != current.path {
        return None;
    }
    let mut matches = list
        .iter()
        .filter(|entry| entry.workspace_id.starts_with("identity:") && entry.path.as_str() == path);
    let entry = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let bound = spaces.values().any(|space| {
        space
            .binding
            .as_ref()
            .is_some_and(|binding| binding.workspace_id == entry.workspace_id)
    });
    if bound {
        return None;
    }
    Some(entry)
}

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
        for record in self.spaces.values_mut() {
            if let Some(synced) = record.synced.as_mut()
                && let Some(found) = list
                    .iter()
                    .find(|binding| binding.workspace_id == synced.workspace.workspace_id)
            {
                synced.workspace.name = found.name.clone();
                synced.workspace.path = found.path.clone();
            }
        }
        let ids: Vec<SpaceId> = self.spaces.keys().copied().collect();
        for id in ids {
            let current = match self
                .spaces
                .get(&id)
                .and_then(|record| record.binding.as_ref())
            {
                Some(binding) => binding.clone(),
                None => continue,
            };
            if let Some(found) = list
                .iter()
                .find(|binding| binding.workspace_id == current.workspace_id)
            {
                if let Some(binding) = self
                    .spaces
                    .get_mut(&id)
                    .and_then(|record| record.binding.as_mut())
                {
                    binding.name = found.name.clone();
                    binding.path = found.path.clone();
                }
            } else if let Some(found) = identity_replacement(&current, list, &self.spaces) {
                if let Some(binding) = self
                    .spaces
                    .get_mut(&id)
                    .and_then(|record| record.binding.as_mut())
                {
                    binding.workspace_id = found.workspace_id.clone();
                    binding.name = found.name.clone();
                    binding.path = found.path.clone();
                }
            } else if complete {
                if let Some(record) = self.spaces.get_mut(&id)
                    && let Some(binding) = record.binding.take()
                {
                    record.removed_workspace = Some(binding.name);
                }
                removed.push(id);
            }
        }
        removed
    }
}
