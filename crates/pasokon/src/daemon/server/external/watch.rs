//! The `/x/{sid}/watch` route: waits until the page session ends.

use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::super::router::AppState;
use super::headers::{empty_answer, refused};

/// How long one watch waits before answering 204 so the page asks again.
const WATCH_WAIT: Duration = Duration::from_secs(25);

pub(crate) async fn watch(State(state): State<AppState>, Path(sid): Path<String>) -> Response {
    let external = state.connections.external();
    let Some(session) = external.find_session(&sid) else {
        return refused(StatusCode::UNAUTHORIZED);
    };
    if !session.live() {
        return refused(StatusCode::UNAUTHORIZED);
    }
    tokio::select! {
        biased;
        _ = session.cut.cancelled() => empty_answer(StatusCode::OK),
        _ = state.shutdown.cancelled() => empty_answer(StatusCode::OK),
        _ = tokio::time::sleep(WATCH_WAIT) => empty_answer(StatusCode::NO_CONTENT),
    }
}
