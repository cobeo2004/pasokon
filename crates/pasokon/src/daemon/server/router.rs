//! Building the local HTTP router.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::middleware;
use axum::routing::{get, post, put};
use tokio_util::sync::CancellationToken;

use super::agent;
use super::error::{no_store, not_found};
use super::external;
use super::guard::{self, GuardState};
use super::operator;
use crate::daemon::Hub;
use crate::daemon::auth::Tokens;
use crate::daemon::desktop::Connections;
use crate::daemon::desktop::clipboard::HostClipboard;
use crate::daemon::desktop::viewer::ViewerRegistry;

/// Shared state for route handlers.
#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) hub: Arc<Hub>,
    pub(crate) connections: Arc<Connections>,
    pub(crate) viewers: Arc<ViewerRegistry>,
    pub(crate) clipboard: Arc<HostClipboard>,
    pub(crate) shutdown: CancellationToken,
    pub(crate) data_dir: PathBuf,
    pub(crate) port: u16,
}

pub(super) fn build_router(
    hub: Arc<Hub>,
    connections: Arc<Connections>,
    viewers: Arc<ViewerRegistry>,
    clipboard: Arc<HostClipboard>,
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
        host: host.clone(),
        token: tokens.agent.clone(),
    };
    let external_guard = external::GuardState {
        host: host.clone(),
        origin: format!("http://{host}"),
    };
    let operator_routes: Router<AppState> = Router::new()
        .route("/snapshot", get(operator::get_snapshot))
        .route("/spaces", post(operator::create_space))
        .route("/spaces/{id}/token", put(operator::put_remote_token))
        .route("/spaces/{id}/external", post(operator::prepare_external))
        .route("/spaces/{id}/logs", get(operator::get_logs))
        .route("/spaces/{id}/run", post(operator::run_space))
        .route("/spaces/{id}/project/run", post(operator::run_project))
        .route("/spaces/{id}/project/output", get(operator::project_output))
        .route("/spaces/{id}/port", put(operator::put_port))
        .route("/spaces/{id}/take", post(operator::take_control))
        .route("/spaces/{id}/hand-back", post(operator::hand_back_control))
        .route(
            "/spaces/{id}/clipboard/send",
            post(operator::send_clipboard),
        )
        .route(
            "/spaces/{id}/clipboard/fetch",
            post(operator::fetch_clipboard),
        )
        .route("/spaces/{id}/viewer", post(operator::open_viewer))
        .route("/viewers/{viewerId}/profile", post(operator::set_profile))
        .route("/viewers/{viewerId}/key", post(operator::request_key))
        .route("/viewers/{viewerId}/input", post(operator::person_input))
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
    let external_routes: Router<AppState> = Router::new()
        .route("/{first}", get(external::enter))
        .route("/{sid}/watch", get(external::watch))
        .route("/{sid}/viewer/", get(external::index))
        .route("/{sid}/viewer/{file}", get(external::file))
        .route("/{sid}/media", get(external::connect))
        .route("/{sid}/{service}/{method}", post(external::call))
        .fallback(external::not_found)
        .method_not_allowed_fallback(external::not_found)
        .route_layer(middleware::from_fn_with_state(
            external_guard,
            external::guard,
        ));
    let data_dir = hub.data_dir().to_path_buf();
    let state = AppState {
        hub,
        connections,
        viewers,
        clipboard,
        shutdown,
        data_dir,
        port,
    };
    Router::new()
        .nest("/v1/operator", operator_routes)
        .nest("/v1/agent", agent_routes)
        .nest("/x", external_routes)
        .fallback(not_found)
        .method_not_allowed_fallback(not_found)
        .layer(middleware::from_fn(no_store))
        .with_state(state)
}
