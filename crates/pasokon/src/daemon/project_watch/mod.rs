//! The file and server watchers that run and end with the local server.

mod file;
mod server;

use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::daemon::Hub;
use crate::daemon::desktop::Connections;

/// Starts both watchers tied to the server's shutdown token.
pub(crate) fn start(hub: Arc<Hub>, connections: Arc<Connections>, shutdown: CancellationToken) {
    file::spawn(Arc::clone(&hub), shutdown.clone());
    server::spawn(hub, connections, shutdown);
}
