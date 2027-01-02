//! Saved project state: committed copies, setup readiness and clearing.

use pasokon_core::{Binding, SpaceId, Synced};

use super::state::Hub;

impl Hub {
    /// Records a committed copy, keeping ready only for the same unchanged workspace.
    pub(crate) fn project_commit_success(
        &self,
        id: SpaceId,
        workspace: Binding,
        files: u64,
        bytes: u64,
        changed: u64,
        removed: u64,
    ) {
        let now = self.now();
        let mut inner = self.lock();
        let updated = {
            let Some(record) = inner.state.spaces.get_mut(&id) else {
                return;
            };
            let same = record
                .synced
                .as_ref()
                .is_some_and(|synced| synced.workspace.workspace_id == workspace.workspace_id);
            let old_ready = record.synced.as_ref().is_some_and(|synced| synced.ready);
            let next = Synced {
                workspace,
                at: now,
                files,
                bytes,
                ready: same && old_ready && changed == 0 && removed == 0,
            };
            if record.synced.as_ref() == Some(&next) {
                false
            } else {
                record.synced = Some(next);
                true
            }
        };
        if updated {
            inner.dirty = true;
            let _ = self.persist(&mut inner);
            drop(inner);
            self.bump();
        }
    }

    /// Records a failed commit: another workspace clears synced, the same only clears ready.
    pub(crate) fn project_commit_failed(&self, id: SpaceId, workspace_id: &str) {
        let mut inner = self.lock();
        let updated = match inner.state.spaces.get_mut(&id) {
            Some(record) => match record.synced.as_mut() {
                Some(synced) if synced.workspace.workspace_id == workspace_id => {
                    if synced.ready {
                        synced.ready = false;
                        true
                    } else {
                        false
                    }
                }
                Some(_) => {
                    record.synced = None;
                    true
                }
                None => false,
            },
            None => false,
        };
        if updated {
            inner.dirty = true;
            let _ = self.persist(&mut inner);
            drop(inner);
            self.bump();
        }
    }

    /// Marks the synced copy ready after a setup that ran through.
    pub(crate) fn project_setup_succeeded(&self, id: SpaceId) {
        let mut inner = self.lock();
        let updated = match inner.state.spaces.get_mut(&id) {
            Some(record) => match record.synced.as_mut() {
                Some(synced) if !synced.ready => {
                    synced.ready = true;
                    true
                }
                _ => false,
            },
            None => false,
        };
        if updated {
            inner.dirty = true;
            let _ = self.persist(&mut inner);
            drop(inner);
            self.bump();
        }
    }

    /// Clears the saved synced copy and all live project state for a computer.
    pub(crate) fn project_clear_all(&self, id: SpaceId) {
        let mut inner = self.lock();
        let mut changed = inner.projects.remove(&id).is_some();
        if let Some(record) = inner.state.spaces.get_mut(&id)
            && record.synced.take().is_some()
        {
            changed = true;
        }
        if changed {
            inner.dirty = true;
            let _ = self.persist(&mut inner);
            drop(inner);
            self.bump();
        }
    }
}
