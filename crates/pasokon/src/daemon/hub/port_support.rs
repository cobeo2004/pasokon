//! Shared glue for the hub's Mac port rules.

use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use pasokon_core::{CoreError, ErrorCode, Power, SpaceId};
use tokio::sync::Mutex as TokioMutex;

use crate::daemon::host_ports::HostPorts;

use super::remote::is_remote;
use super::state::{Hub, Inner, ensure_open};
use super::types::{
    daemon_not_running_error, space_busy_error, space_not_found_error, space_not_running_error,
};

const BACKEND_LIMIT: Duration = Duration::from_secs(15);
const REMOTE_PORT: &str = "This works only for computers on this Mac.";
const OPEN_FAILED: &str = "The port could not be opened.";
const CLOSE_FAILED: &str = "The port could not be closed.";

/// One open Mac port for a Space, kept until its close succeeds.
#[derive(Clone, Copy)]
pub(crate) struct PortEntry {
    pub(crate) port: u16,
    pub(crate) closing: bool,
}

/// Clears the port worker flag when its task ends, even by a panic.
pub(super) struct PortWorkerGuard {
    hub: Arc<Hub>,
}

impl PortWorkerGuard {
    pub(super) fn new(hub: Arc<Hub>) -> Self {
        Self { hub }
    }
}

impl Drop for PortWorkerGuard {
    fn drop(&mut self) {
        self.hub.lock().ports_worker = false;
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Hub {
    pub(super) fn port_turn(&self, id: SpaceId) -> Arc<TokioMutex<()>> {
        let mut turns = lock(&self.port_turns);
        Arc::clone(
            turns
                .entry(id)
                .or_insert_with(|| Arc::new(TokioMutex::new(()))),
        )
    }

    pub(super) fn host_ports(&self) -> HostPorts {
        lock(&self.host_ports).clone()
    }

    #[cfg(feature = "testing")]
    pub fn set_host_ports(&self, host_ports: HostPorts) {
        *lock(&self.host_ports) = host_ports;
    }

    pub(super) fn strong(&self) -> Option<Arc<Self>> {
        lock(&self.self_ref).as_ref().and_then(Weak::upgrade)
    }

    pub(super) async fn backend_port(
        &self,
        id: SpaceId,
        port: Option<u16>,
    ) -> Result<(), CoreError> {
        match tokio::time::timeout(BACKEND_LIMIT, self.backend.set_host_port(id, port)).await {
            Ok(result) => result,
            Err(_) => {
                let message = if port.is_some() {
                    OPEN_FAILED
                } else {
                    CLOSE_FAILED
                };
                Err(CoreError::new(ErrorCode::BackendFailed, message))
            }
        }
    }

    pub(crate) async fn backend_closed(&self, id: SpaceId) -> bool {
        match self.backend_port(id, None).await {
            Ok(()) => true,
            Err(error) => error.code == ErrorCode::SpaceNotFound,
        }
    }

    pub(crate) fn remove_entry(&self, id: SpaceId) -> bool {
        let removed = self.lock().ports.remove(&id).is_some();
        if removed {
            self.bump();
        }
        removed
    }

    pub(crate) async fn close_port_best_effort(&self, id: SpaceId) {
        let _ = self.close_port(id).await;
    }

    pub(super) fn check_local_space(inner: &Inner, id: SpaceId) -> Result<(), CoreError> {
        match inner.state.spaces.get(&id) {
            None => Err(space_not_found_error()),
            Some(record) if is_remote(record) => Err(remote_port_error()),
            Some(_) => Ok(()),
        }
    }

    pub(super) fn open_post_error(&self, id: SpaceId) -> Option<CoreError> {
        let inner = self.lock();
        if inner.closing {
            return Some(daemon_not_running_error());
        }
        if inner.ops.contains_key(&id) {
            return Some(space_busy_error());
        }
        match inner.state.spaces.get(&id) {
            None => Some(space_not_found_error()),
            Some(record) if is_remote(record) => Some(remote_port_error()),
            Some(_) => {
                let running = inner
                    .runtime
                    .get(&id)
                    .is_some_and(|runtime| runtime.runtime.power == Power::Running);
                (!running).then(space_not_running_error)
            }
        }
    }

    pub(super) async fn close_failed_open(&self, id: SpaceId) {
        if let Some(entry) = self.lock().ports.get_mut(&id) {
            entry.closing = true;
        }
        if self.backend_closed(id).await {
            self.remove_entry(id);
        }
    }
}

impl Inner {
    /// Marks the ports of containers that stopped or went without the hub, so
    /// the port worker closes what Cua saved for their next start.
    pub(super) fn close_ports_of_stopped(&mut self) {
        for (id, entry) in &mut self.ports {
            let up = self.runtime.get(id).is_some_and(|runtime| {
                matches!(runtime.runtime.power, Power::Running | Power::Paused)
            });
            if !up && !self.ops.contains_key(id) {
                entry.closing = true;
            }
        }
    }

    /// Drops the port of a stopped container. One whose close failed is
    /// closed again when the container runs, whoever starts it.
    pub(super) fn drop_stopped_port(&mut self, id: SpaceId) {
        if self.ports.remove(&id).is_some() {
            self.ports_checked.remove(&id);
        }
    }
}

pub(super) fn admit_open(inner: &Inner, id: SpaceId) -> Result<(), CoreError> {
    ensure_open(inner)?;
    match inner.state.spaces.get(&id) {
        None => return Err(space_not_found_error()),
        Some(record) if is_remote(record) => return Err(remote_port_error()),
        Some(_) => {}
    }
    if inner.ops.contains_key(&id) {
        return Err(space_busy_error());
    }
    let running = inner
        .runtime
        .get(&id)
        .is_some_and(|runtime| runtime.runtime.power == Power::Running);
    if !running {
        return Err(space_not_running_error());
    }
    Ok(())
}

fn remote_port_error() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, REMOTE_PORT)
}
