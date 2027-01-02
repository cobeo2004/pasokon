//! The state of one setup or start job.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use pasokon_core::{CoreError, Limits, SpaceId};
use tokio_util::sync::CancellationToken;

use super::busy;
use super::errors;
use crate::daemon::desktop::command::StopHandle;
use crate::daemon::desktop::connection::Connection;

pub(crate) struct Job {
    pub(crate) id: SpaceId,
    pub(crate) connection: Connection,
    pub(crate) root: PathBuf,
    pub(crate) source: String,
    pub(crate) limits: Limits,
    pub(crate) busy: Arc<busy::Guard>,
    pub(crate) step: StopHandle,
    pub(crate) server_stop: StopHandle,
    pub(crate) ready: Arc<AtomicBool>,
    pub(crate) caller_gone: CancellationToken,
    pub(crate) cancelled: CancellationToken,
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
