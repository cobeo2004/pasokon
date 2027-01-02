//! The `/x/{sid}/watch` route: says at once whether the page session is live.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::super::router::AppState;
use super::headers::{empty_answer, refused};

/// Answers 204 while the session lives and 401 once it ended. It never waits:
/// a browser keeps only six connections to us for all viewer tabs together.
pub(crate) async fn watch(State(state): State<AppState>, Path(sid): Path<String>) -> Response {
    let external = state.connections.external();
    match external.find_session(&sid) {
        Some(session) if session.live() => empty_answer(StatusCode::NO_CONTENT),
        _ => refused(StatusCode::UNAUTHORIZED),
    }
}
