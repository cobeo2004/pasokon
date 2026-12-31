//! One acquisition of a Space's client, with reset state shared per connection.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cua_spacesd_client::{Error as ClientError, SpacesdClient};
use pasokon_core::{CoreError, SpaceId};

use super::connections::{Connections, Timeouts};
use super::errors;

/// One acquisition of a Space's client, with reset state shared per connection.
#[derive(Clone)]
pub(crate) struct Connection {
    client: SpacesdClient,
    reset_needed: Arc<AtomicBool>,
    connections: Arc<Connections>,
    id: SpaceId,
    timeouts: Timeouts,
}

impl Connection {
    pub(super) fn new(
        client: SpacesdClient,
        reset_needed: Arc<AtomicBool>,
        connections: Arc<Connections>,
        id: SpaceId,
        timeouts: Timeouts,
    ) -> Self {
        Self {
            client,
            reset_needed,
            connections,
            id,
            timeouts,
        }
    }

    pub(crate) fn client(&self) -> &SpacesdClient {
        &self.client
    }
    pub(crate) fn space_id(&self) -> SpaceId {
        self.id
    }
    pub(crate) fn connections(&self) -> &Arc<Connections> {
        &self.connections
    }

    pub(crate) fn timeouts(&self) -> Timeouts {
        self.timeouts
    }

    pub(crate) fn fail(&self, error: ClientError) -> CoreError {
        self.fail_with(error, errors::from_client)
    }

    pub(crate) fn fail_with(
        &self,
        error: ClientError,
        map: fn(&ClientError) -> CoreError,
    ) -> CoreError {
        if errors::drops_connection(&error) {
            self.connections.drop_entry(self.id, &self.reset_needed);
        }
        map(&error)
    }

    pub(crate) fn timed_out(&self) -> CoreError {
        self.connections.drop_entry(self.id, &self.reset_needed);
        errors::timeout_error()
    }

    #[cfg(feature = "testing")]
    pub(crate) fn take_fail_release(&self) -> bool {
        self.connections.take_fail_release()
    }

    pub(crate) async fn request<T, F, Fut, E>(
        &self,
        limit: Duration,
        call: F,
    ) -> Result<T, CoreError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        E: Into<ClientError>,
    {
        self.request_with(limit, call, errors::from_client).await
    }

    pub(crate) async fn request_file<T, F, Fut, E>(
        &self,
        limit: Duration,
        call: F,
    ) -> Result<T, CoreError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        E: Into<ClientError>,
    {
        self.request_with(limit, call, errors::file_from_client)
            .await
    }

    /// Sends one request and returns the raw client error for inspection.
    pub(crate) async fn request_client<T, F, Fut, E>(
        &self,
        limit: Duration,
        call: F,
    ) -> Result<T, ClientError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        E: Into<ClientError>,
    {
        match tokio::time::timeout(limit, call()).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(error.into()),
            Err(_) => Err(ClientError::Timeout(limit)),
        }
    }

    async fn request_with<T, F, Fut, E>(
        &self,
        limit: Duration,
        call: F,
        map: fn(&ClientError) -> CoreError,
    ) -> Result<T, CoreError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        E: Into<ClientError>,
    {
        match tokio::time::timeout(limit, call()).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(self.fail_with(error.into(), map)),
            Err(_) => Err(self.timed_out()),
        }
    }

    pub(crate) fn needs_reset(&self) -> bool {
        self.reset_needed.load(Ordering::SeqCst)
    }

    pub(crate) fn reset_done(&self) {
        self.reset_needed.store(false, Ordering::SeqCst);
    }

    pub(crate) fn require_reset(&self) {
        self.reset_needed.store(true, Ordering::SeqCst);
    }
}
