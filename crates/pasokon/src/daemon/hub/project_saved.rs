//! Saved project state: committed copies, setup readiness and clearing.

use std::fmt;

use pasokon_core::{Binding, SpaceId, Synced};

use super::state::Hub;

/// What one committed copy wrote, with the job serial that commits it.
pub(crate) struct CommitReport {
    pub(crate) workspace: Binding,
    pub(crate) files: u64,
    pub(crate) bytes: u64,
    pub(crate) changed: u64,
    pub(crate) removed: u64,
    pub(crate) serial: u64,
}

impl fmt::Debug for CommitReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommitReport")
            .field("workspace", &"[private]")
            .field("files", &self.files)
            .field("bytes", &self.bytes)
            .field("changed", &self.changed)
            .field("removed", &self.removed)
            .field("serial", &self.serial)
            .finish()
    }
}

impl Hub {
    /// Notes that a commit runs in its own task, or that it ended, so closing can wait for it.
    pub(crate) fn project_committing(&self, id: SpaceId, serial: u64, running: bool) {
        {
            let mut inner = self.lock();
            match inner.projects.get_mut(&id) {
                Some(live) if live.job_serial == serial => live.committing = running,
                _ => return,
            }
        }
        if !running {
            self.bump();
        }
    }

    /// Records a committed copy, keeping ready only for the same unchanged workspace.
    pub(crate) fn project_commit_success(&self, id: SpaceId, report: CommitReport) {
        let CommitReport {
            workspace,
            files,
            bytes,
            changed,
            removed,
            serial,
        } = report;
        let now = self.now();
        let mut inner = self.lock();
        if !inner
            .projects
            .get(&id)
            .is_some_and(|live| live.job_serial == serial)
        {
            return;
        }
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

    /// Records a failed commit: another workspace clears synced, the same only clears ready;
    /// a refused `other_project` leaves another workspace alone and only clears our own.
    pub(crate) fn project_commit_failed(
        &self,
        id: SpaceId,
        workspace_id: &str,
        serial: u64,
        other_project: bool,
    ) {
        let mut inner = self.lock();
        if !inner
            .projects
            .get(&id)
            .is_some_and(|live| live.job_serial == serial)
        {
            return;
        }
        let updated = match inner.state.spaces.get_mut(&id) {
            Some(record) => {
                let same = record
                    .synced
                    .as_ref()
                    .is_some_and(|synced| synced.workspace.workspace_id == workspace_id);
                if other_project {
                    if same {
                        record.synced = None;
                        true
                    } else {
                        false
                    }
                } else {
                    match record.synced.as_mut() {
                        Some(synced) if same => {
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
                    }
                }
            }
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
    pub(crate) fn project_setup_succeeded(&self, id: SpaceId, serial: u64) {
        let mut inner = self.lock();
        if !inner
            .projects
            .get(&id)
            .is_some_and(|live| live.job_serial == serial)
        {
            return;
        }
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

    /// Clears the saved synced copy and all parts of a computer's live project state, keeping
    /// its entry so a new job gets a fresh serial and an old guard cannot end it.
    pub(crate) fn project_clear_all(&self, id: SpaceId) {
        let mut inner = self.lock();
        let live = inner.projects.entry(id).or_default();
        let had_live = live.manifest.is_some()
            || live.ready_url.is_some()
            || live.job.is_some()
            || live.cancel.is_some()
            || live.cancelled_by.is_some()
            || live.server.is_some()
            || live.failure.is_some()
            || live.output.is_some();
        let next_serial = live.job_serial.wrapping_add(1);
        let next_server_serial = live.server_serial.wrapping_add(1);
        *live = super::project_types::ProjectLive {
            job_serial: next_serial,
            server_serial: next_server_serial,
            ..Default::default()
        };
        let mut changed = had_live;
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
