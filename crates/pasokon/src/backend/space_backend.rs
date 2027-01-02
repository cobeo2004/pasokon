//! The trait every Space backend implements.

use async_trait::async_trait;
use cua_spacesd_client::SpacesdClient;
use pasokon_core::{Backend, CoreError, DockerMemory, SpaceId};

use super::types::{CreateRequest, ProgressSink, SpaceLogs, SpaceRuntime};

/// One backend that can create, list and control Spaces.
///
/// The caller runs one operation at a time per Space; the backend does not lock.
#[async_trait]
pub trait SpaceBackend: Send + Sync {
    /// Returns which kind of backend this is.
    fn kind(&self) -> Backend;

    /// Lists the Spaces this backend owns, skipping runtimes in an unknown state.
    async fn list(&self) -> Result<Vec<SpaceRuntime>, CoreError>;

    /// Reports Docker memory totals, or `None` for a backend that does not use Docker.
    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError>;

    /// Creates a Space and leaves it running.
    ///
    /// If a Space with this id is already running, paused or stopped, this returns
    /// `invalid_input` and leaves that Space untouched; otherwise it creates it.
    /// To abandon a create, call `cancel_create`; do not drop the future.
    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError>;

    /// Cancels a create that is still running.
    ///
    /// It is ok when nothing is being created and never deletes a finished Space.
    /// The cancelled create returns `backend_failed`, "The create was cancelled.",
    /// and leaves no container.
    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError>;

    /// Starts a stopped or paused Space and waits for its desktop.
    ///
    /// A running Space is ok unchanged; an unknown Space is `space_not_found`.
    async fn start(&self, id: SpaceId) -> Result<(), CoreError>;

    /// Pauses a running Space, keeping its memory.
    ///
    /// A paused Space is ok unchanged; a stopped Space is `space_not_running`;
    /// an unknown Space is `space_not_found`.
    async fn pause(&self, id: SpaceId) -> Result<(), CoreError>;

    /// Stops a running or paused Space and frees its memory.
    ///
    /// A stopped Space is ok unchanged; an unknown Space is `space_not_found`.
    async fn stop(&self, id: SpaceId) -> Result<(), CoreError>;

    /// Deletes a Space in any power state.
    ///
    /// An unknown Space is `space_not_found`.
    async fn delete(&self, id: SpaceId) -> Result<(), CoreError>;

    /// Returns a client connected to a running Space.
    ///
    /// A paused or stopped Space is `space_not_running`; an unknown Space is
    /// `space_not_found`.
    async fn connect(&self, id: SpaceId) -> Result<SpacesdClient, CoreError>;

    /// Returns the last lines of the Space's own console, in any power state.
    ///
    /// It may run beside another operation on the same Space. An unknown Space is
    /// `space_not_found`.
    async fn logs(&self, id: SpaceId) -> Result<SpaceLogs, CoreError>;

    /// Opens one Mac localhost port for the Space, or closes it with `None`.
    ///
    /// `Some` needs a running Space (`space_not_running`); `None` works in any
    /// power state. An unknown Space is `space_not_found`.
    async fn set_host_port(&self, id: SpaceId, port: Option<u16>) -> Result<(), CoreError>;
}
