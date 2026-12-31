//! Building the local HTTP router and serving it on loopback.

use std::sync::Arc;
#[cfg(feature = "testing")]
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post, put};
use pasokon_core::{CoreError, ErrorCode};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::agent;
use super::guard::{self, GuardState};
use super::operator;
use crate::daemon::Hub;
use crate::daemon::auth::Tokens;
use crate::daemon::desktop::{Connections, Timeouts};
use crate::daemon::log;

/// Shared state for route handlers.
#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) hub: Arc<Hub>,
    pub(crate) connections: Arc<Connections>,
    pub(crate) shutdown: CancellationToken,
}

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
        Self::start_with(hub, shutdown, Timeouts::default()).await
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
        )
        .await
    }

    async fn start_with(
        hub: Arc<Hub>,
        shutdown: CancellationToken,
        timeouts: Timeouts,
    ) -> Result<Self, CoreError> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| server_error())?;
        let address = listener.local_addr().map_err(|_| server_error())?;
        let port = address.port();
        let tokens = Tokens::generate()?;
        let connections = Arc::new(Connections::new_with_timeouts(Arc::clone(&hub), timeouts));
        #[cfg(feature = "testing")]
        let kept_connections = Arc::clone(&connections);
        let app = build_router(hub, connections, port, &tokens, shutdown.clone());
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

fn build_router(
    hub: Arc<Hub>,
    connections: Arc<Connections>,
    port: u16,
    tokens: &Tokens,
    shutdown: CancellationToken,
) -> Router {
    let host = format!("127.0.0.1:{port}");
    let operator_guard = GuardState {
        host: host.clone(),
        token: tokens.operator.clone(),
    };
    let agent_guard = GuardState {
        host,
        token: tokens.agent.clone(),
    };
    let operator_routes: Router<AppState> = Router::new()
        .route("/snapshot", get(operator::get_snapshot))
        .route("/spaces", post(operator::create_space))
        .route("/spaces/{id}/run", post(operator::run_space))
        .route("/spaces/{id}/take", post(operator::take_control))
        .route("/spaces/{id}/hand-back", post(operator::hand_back_control))
        .route("/orphans/{runtimeId}/run", post(operator::run_orphan))
        .route("/workspaces/sync", post(operator::sync_workspaces))
        .route("/workspaces/removed", post(operator::remove_workspace))
        .route("/settings", put(operator::put_settings))
        .fallback(not_found)
        .method_not_allowed_fallback(not_found)
        .route_layer(middleware::from_fn_with_state(operator_guard, guard::guard));
    let agent_routes: Router<AppState> = Router::new()
        .route("/info", get(agent::info))
        .route("/tools/{name}", post(agent::call_tool))
        .fallback(not_found)
        .method_not_allowed_fallback(not_found)
        .route_layer(middleware::from_fn_with_state(agent_guard, guard::guard));
    let state = AppState {
        hub,
        connections,
        shutdown,
    };
    Router::new()
        .nest("/v1/operator", operator_routes)
        .nest("/v1/agent", agent_routes)
        .fallback(not_found)
        .method_not_allowed_fallback(not_found)
        .layer(middleware::from_fn(no_store))
        .with_state(state)
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn not_found() -> Response {
    log::refused(404);
    let mut response = Response::new(Body::from("{}"));
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}

fn server_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The local server could not start.",
    )
}
