//! Serving the five pinned viewer page files for a live page session.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::super::router::AppState;
use super::headers::{closed_error, closed_page, page_response, refused};
use crate::daemon::external::page_spec;

const OUR_INDEX: &str = include_str!("page/index.html");
const OUR_SCRIPT: &str = include_str!("page/pasokon.js");

pub(crate) async fn index(State(state): State<AppState>, Path(sid): Path<String>) -> Response {
    serve(&state, &sid, "")
}

pub(crate) async fn file(
    State(state): State<AppState>,
    Path((sid, name)): Path<(String, String)>,
) -> Response {
    serve(&state, &sid, &name)
}

fn serve(state: &AppState, sid: &str, name: &str) -> Response {
    let external = state.connections.external();
    let Some(session) = external.find_session(sid) else {
        return closed_page();
    };
    if !session.live() {
        return closed_page();
    }
    if let Some((content_type, bytes)) = our_file(name) {
        return page_response(content_type, bytes.as_bytes(), state.port);
    }
    let Some(spec) = page_spec(name) else {
        return refused(StatusCode::NOT_FOUND);
    };
    let Some(pages) = external.cached_pages() else {
        return closed_error();
    };
    let Some((content_type, bytes)) = pages.get(spec.name) else {
        return closed_error();
    };
    page_response(content_type, bytes, state.port)
}

fn our_file(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "" | "index.html" => Some(("text/html; charset=utf-8", OUR_INDEX)),
        "pasokon.js" => Some(("text/javascript; charset=utf-8", OUR_SCRIPT)),
        _ => None,
    }
}
