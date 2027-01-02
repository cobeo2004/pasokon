//! Project job registration, progress, saved synced state and live updates.

use std::sync::Arc;
use std::time::Instant;

use pasokon_core::{Binding, CoreError, ErrorCode, SpaceId, Synced};
use tokio_util::sync::CancellationToken;

use super::project_types::{
    FailureView, JobBy, JobStep, JobView, NO_WORKSPACE_MESSAGE, OutputView,
};
use super::state::Hub;
use super::types::{daemon_not_running_error, space_busy_error, space_not_found_error};

/// How often copy progress may bump the change number.
const PROGRESS_MS: u128 = 500;

/// Keeps one project job registered until it ends in any way.
pub(crate) struct JobGuard {
    hub: Arc<Hub>,
    id: SpaceId,
    serial: u64,
    armed: bool,
}

impl JobGuard {
    /// Returns the serial this job was registered under.
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    /// Records the job's last failure and output, if any, and ends it.
    pub(crate) fn finish(mut self, failure: Option<FailureView>, output: Option<OutputView>) {
        self.armed = false;
        self.hub.finish_job(self.id, self.serial, failure, output);
    }
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        if self.armed {
            self.hub.abort_job(self.id, self.serial);
        }
    }
}

impl Hub {
    /// Registers a job right after its busy guard is taken and clears old failure and output.
    pub(crate) fn begin_project_job(
        self: &Arc<Self>,
        id: SpaceId,
        by: JobBy,
        cancel: CancellationToken,
    ) -> JobGuard {
        let now = self.now();
        let serial = {
            let mut inner = self.lock();
            let live = inner.projects.entry(id).or_default();
            live.job_serial = live.job_serial.wrapping_add(1);
            let serial = live.job_serial;
            live.job = Some(JobView {
                step: JobStep::Checking,
                by,
                started_at: now,
                done: None,
                total: None,
            });
            live.cancel = Some(cancel);
            live.cancelled_by = None;
            live.failure = None;
            live.output = None;
            live.last_progress_bump = None;
            serial
        };
        self.bump();
        JobGuard {
            hub: Arc::clone(self),
            id,
            serial,
            armed: true,
        }
    }

    fn finish_job(
        &self,
        id: SpaceId,
        serial: u64,
        failure: Option<FailureView>,
        output: Option<OutputView>,
    ) {
        let changed = {
            let mut inner = self.lock();
            match inner.projects.get_mut(&id) {
                Some(live) if live.job_serial == serial && live.job.is_some() => {
                    live.job = None;
                    live.cancel = None;
                    live.cancelled_by = None;
                    live.last_progress_bump = None;
                    if let Some(failure) = failure {
                        live.failure = Some(failure);
                        live.output = output;
                    }
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.bump();
        }
    }

    fn abort_job(&self, id: SpaceId, serial: u64) {
        let changed = {
            let mut inner = self.lock();
            match inner.projects.get_mut(&id) {
                Some(live) if live.job_serial == serial && live.job.is_some() => {
                    live.job = None;
                    live.cancel = None;
                    live.cancelled_by = None;
                    live.last_progress_bump = None;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.bump();
        }
    }

    /// Updates one job's step, bumping at once; progress is cleared off copying.
    pub(crate) fn project_step(&self, id: SpaceId, step: JobStep, serial: u64) {
        let changed = {
            let mut inner = self.lock();
            let Some(live) = inner.projects.get_mut(&id) else {
                return;
            };
            if live.job_serial != serial {
                return;
            }
            let Some(job) = live.job.as_mut() else {
                return;
            };
            let mut changed = false;
            if job.step != step {
                job.step = step;
                changed = true;
            }
            if step != JobStep::Copying && (job.done.is_some() || job.total.is_some()) {
                job.done = None;
                job.total = None;
                changed = true;
            }
            if changed {
                live.last_progress_bump = None;
            }
            changed
        };
        if changed {
            self.bump();
        }
    }

    /// Starts the copying step with its file total.
    pub(crate) fn project_copying(&self, id: SpaceId, total: u64, serial: u64) {
        let changed = {
            let mut inner = self.lock();
            let Some(live) = inner.projects.get_mut(&id) else {
                return;
            };
            if live.job_serial != serial {
                return;
            }
            let Some(job) = live.job.as_mut() else {
                return;
            };
            let changed =
                job.step != JobStep::Copying || job.done != Some(0) || job.total != Some(total);
            job.step = JobStep::Copying;
            job.done = Some(0);
            job.total = Some(total);
            if changed {
                live.last_progress_bump = Some(Instant::now());
            }
            changed
        };
        if changed {
            self.bump();
        }
    }

    /// Updates copy progress, bumping the change number at most twice a second.
    pub(crate) fn project_copy_progress(&self, id: SpaceId, done: u64, total: u64, serial: u64) {
        let bump = {
            let mut inner = self.lock();
            let Some(live) = inner.projects.get_mut(&id) else {
                return;
            };
            if live.job_serial != serial {
                return;
            }
            if live
                .job
                .as_ref()
                .is_none_or(|job| job.step != JobStep::Copying)
            {
                return;
            }
            if live
                .job
                .as_ref()
                .is_some_and(|job| job.done == Some(done) && job.total == Some(total))
            {
                return;
            }
            if let Some(job) = live.job.as_mut() {
                job.done = Some(done);
                job.total = Some(total);
            }
            let now = Instant::now();
            let due = live
                .last_progress_bump
                .is_none_or(|at| now.saturating_duration_since(at).as_millis() >= PROGRESS_MS);
            if due {
                live.last_progress_bump = Some(now);
            }
            due
        };
        if bump {
            self.bump();
        }
    }

    /// Refuses an agent's job when the workspace it resolved before waiting is no longer the
    /// computer's: a reset or another sync may have come first.
    pub(crate) fn project_same_workspace(
        &self,
        id: SpaceId,
        workspace_id: &str,
    ) -> Result<(), CoreError> {
        let (binding, synced) = self.project_space_state(id)?;
        match binding.or_else(|| synced.map(|synced| synced.workspace)) {
            Some(now) if now.workspace_id == workspace_id => Ok(()),
            Some(_) => Err(space_busy_error()),
            None => Err(CoreError::new(
                ErrorCode::PathNotAllowed,
                NO_WORKSPACE_MESSAGE,
            )),
        }
    }

    /// Returns the saved workspace binding and synced copy of a computer.
    pub(crate) fn project_space_state(
        &self,
        id: SpaceId,
    ) -> Result<(Option<Binding>, Option<Synced>), CoreError> {
        let inner = self.lock();
        if inner.closing {
            return Err(daemon_not_running_error());
        }
        let record = inner
            .state
            .spaces
            .get(&id)
            .ok_or_else(space_not_found_error)?;
        Ok((record.binding.clone(), record.synced.clone()))
    }
}
