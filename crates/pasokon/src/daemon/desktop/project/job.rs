//! The state of one setup or start job.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use pasokon_core::{Limits, SpaceId};
use tokio_util::sync::CancellationToken;

use super::busy;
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
