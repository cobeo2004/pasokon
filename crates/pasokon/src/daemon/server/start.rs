//! Starting the loopback HTTP server and serving it until shutdown.

#[cfg(feature = "testing")]
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(feature = "testing")]
use std::time::Duration;

use pasokon_core::CoreError;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::error::server_error;
use super::router::build_router;
use crate::daemon::Hub;
use crate::daemon::auth::Tokens;
use crate::daemon::desktop::clipboard::HostClipboard;
use crate::daemon::desktop::{Connections, Timeouts};

/// A running loopback server, its tokens and its shutdown token.
pub struct RunningServer {
    port: u16,
    operator: String,
    agent: String,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
    #[cfg(feature = "testing")]
    connections: Arc<Connections>,
}

impl RunningServer {
    /// Binds a loopback port and serves until its own shutdown token is cancelled.
    pub async fn start(hub: Arc<Hub>) -> Result<Self, CoreError> {
        Self::start_with_shutdown(hub, CancellationToken::new()).await
    }

    /// Binds a loopback port and serves until `shutdown` is cancelled.
    pub async fn start_with_shutdown(
        hub: Arc<Hub>,
        shutdown: CancellationToken,
    ) -> Result<Self, CoreError> {
        Self::start_with(hub, shutdown, Timeouts::default(), default_clipboard()).await
    }

    /// Starts with shortened desktop request and release limits for tests.
    #[cfg(feature = "testing")]
    pub async fn start_with_timeouts(
        hub: Arc<Hub>,
        request: Duration,
        launch: Duration,
        release: Duration,
    ) -> Result<Self, CoreError> {
        Self::start_with_timeouts_and_transfer(
            hub,
            request,
            launch,
            Duration::from_secs(60),
            release,
        )
        .await
    }

    /// Starts with shortened desktop request, transfer and release limits for tests.
    #[cfg(feature = "testing")]
    pub async fn start_with_timeouts_and_transfer(
        hub: Arc<Hub>,
        request: Duration,
        launch: Duration,
        transfer: Duration,
        release: Duration,
    ) -> Result<Self, CoreError> {
        Self::start_with(
            hub,
            CancellationToken::new(),
            Timeouts {
                request,
                launch,
                transfer,
                release,
            },
            default_clipboard(),
        )
        .await
    }

    /// Starts with the host clipboard tool paths and limit given by a test.
    #[cfg(feature = "testing")]
    pub async fn start_with_clipboard(
        hub: Arc<Hub>,
        read: PathBuf,
        write: PathBuf,
        limit: Duration,
    ) -> Result<Self, CoreError> {
        let clipboard = Arc::new(HostClipboard::with_limit(read, write, limit));
        Self::start_with(
            hub,
            CancellationToken::new(),
            Timeouts::default(),
            clipboard,
        )
        .await
    }

    /// Starts with the expected viewer page hashes given by a test.
    #[cfg(feature = "testing")]
    pub async fn start_with_viewer_hashes(
        hub: Arc<Hub>,
        hashes: [String; 5],
    ) -> Result<Self, CoreError> {
        Self::start_server(
            hub,
            CancellationToken::new(),
            Timeouts::default(),
            default_clipboard(),
            Some(hashes),
        )
        .await
    }

    async fn start_with(
        hub: Arc<Hub>,
        shutdown: CancellationToken,
        timeouts: Timeouts,
        clipboard: Arc<HostClipboard>,
    ) -> Result<Self, CoreError> {
        Self::start_server(hub, shutdown, timeouts, clipboard, None).await
    }

    async fn start_server(
        hub: Arc<Hub>,
        shutdown: CancellationToken,
        timeouts: Timeouts,
        clipboard: Arc<HostClipboard>,
        viewer_hashes: Option<[String; 5]>,
    ) -> Result<Self, CoreError> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| server_error())?;
        let address = listener.local_addr().map_err(|_| server_error())?;
        let port = address.port();
        let tokens = Tokens::generate()?;
        let connections = Connections::new_with_timeouts(Arc::clone(&hub), timeouts);
        #[cfg(feature = "testing")]
        if let Some(hashes) = viewer_hashes {
            connections.external().set_expected_hashes(hashes);
        }
        #[cfg(not(feature = "testing"))]
        let _ = viewer_hashes;
        let viewers = connections.viewers();
        #[cfg(feature = "testing")]
        let kept_connections = Arc::clone(&connections);
        let app = build_router(
            hub,
            connections,
            viewers,
            clipboard,
            port,
            &tokens,
            shutdown.clone(),
        );
        let operator = tokens.operator.as_str().to_string();
        let agent = tokens.agent.as_str().to_string();
        let serve_shutdown = shutdown.clone();
        let task = tokio::spawn(async move {
            let signal = async move {
                serve_shutdown.cancelled().await;
            };
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(signal)
                .await;
        });
        Ok(Self {
            port,
            operator,
            agent,
            shutdown,
            task,
            #[cfg(feature = "testing")]
            connections: kept_connections,
        })
    }

    /// Returns the bound loopback port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Returns the operator token text.
    pub fn operator_token(&self) -> &str {
        &self.operator
    }

    /// Returns the agent token text.
    pub fn agent_token(&self) -> &str {
        &self.agent
    }

    /// Returns the token that stops the server.
    pub fn shutdown_token(&self) -> CancellationToken {
        self.shutdown.clone()
    }

    /// Cancels the server's shutdown token.
    pub fn stop(&self) {
        self.shutdown.cancel();
    }

    /// Waits for the serve task to end.
    pub async fn wait(self) {
        let _ = self.task.await;
    }

    /// Makes the next held-input release return a fixed failure, for tests.
    #[cfg(feature = "testing")]
    pub fn fail_next_release(&self) {
        self.connections.fail_next_release();
    }

    /// Returns how many viewer agent-action tasks are still running.
    #[cfg(feature = "testing")]
    pub fn agent_tasks(&self) -> usize {
        self.connections.viewers().agent_tasks()
    }

    /// Runs `hook` once just after a host read path is resolved, for tests.
    #[cfg(feature = "testing")]
    pub fn set_host_open_hook(&self, path: &str, hook: impl FnOnce() + Send + 'static) {
        crate::daemon::desktop::files::set_host_read_hook(path, hook);
    }

    /// Runs `hook` once just before a host write links its file, for tests.
    #[cfg(feature = "testing")]
    pub fn set_host_write_hook(&self, path: &str, hook: impl FnOnce() + Send + 'static) {
        crate::daemon::desktop::files::set_host_write_hook(path, hook);
    }

    /// Makes the next host write `linkat` for this path answer `NOTSUP`, for tests.
    #[cfg(feature = "testing")]
    pub fn set_host_link_notsup_hook(&self, path: &str) {
        crate::daemon::desktop::files::set_host_link_notsup_hook(path);
    }
}

fn default_clipboard() -> Arc<HostClipboard> {
    #[cfg(feature = "testing")]
    {
        Arc::new(HostClipboard::missing())
    }
    #[cfg(not(feature = "testing"))]
    {
        Arc::new(HostClipboard::default())
    }
}
