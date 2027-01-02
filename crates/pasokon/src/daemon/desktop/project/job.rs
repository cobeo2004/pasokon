//! The state of one setup or start job.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use pasokon_core::{Binding, CoreError, Limits, SpaceId};
use tokio_util::sync::CancellationToken;

use super::busy;
use super::errors;
use super::sync::SyncJob;
use crate::daemon::Hub;
use crate::daemon::desktop::command::StopHandle;
use crate::daemon::desktop::connection::Connection;

pub(crate) struct Job {
    pub(crate) id: SpaceId,
    pub(crate) serial: u64,
    pub(crate) hub: Arc<Hub>,
    pub(crate) connection: Connection,
    pub(crate) root: PathBuf,
    pub(crate) workspace: Binding,
    pub(crate) source: String,
    pub(crate) limits: Limits,
    pub(crate) busy: Arc<busy::Guard>,
    pub(crate) step: StopHandle,
    pub(crate) server_stop: StopHandle,
    pub(crate) ready: Arc<AtomicBool>,
    pub(crate) caller_gone: CancellationToken,
    pub(crate) cancelled: CancellationToken,
    pub(crate) person: bool,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("id", &self.id)
            .field("root", &"[private]")
            .field("workspace", &"[private]")
            .field("source", &self.source)
            .field("person", &self.person)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for SyncJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncJob")
            .field("id", &self.id)
            .field("root", &"[private]")
            .field("workspace", &"[private]")
            .field("source", &self.source)
            .field("replace", &self.replace)
            .field("person", &self.person)
            .finish_non_exhaustive()
    }
}

impl Job {
    /// Refuses to go on for a caller that has left.
    pub(crate) fn check_caller(&self) -> Result<(), CoreError> {
        if self.caller_gone.is_cancelled() {
            return Err(errors::caller_gone_error());
        }
        Ok(())
    }
}
