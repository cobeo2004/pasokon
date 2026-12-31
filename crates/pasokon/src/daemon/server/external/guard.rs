//! The `/x` middleware: exact Host, same-origin page and browser fetch checks.

use axum::extract::{Request, State};
use axum::http::Method;
use axum::http::header::{HOST, ORIGIN};
use axum::middleware::Next;
use axum::response::Response;

use super::headers::{is_websocket, refused};
use axum::http::StatusCode;

/// The exact loopback Host and Origin the `/x` routes answer.
#[derive(Clone)]
pub(crate) struct GuardState {
    pub(crate) host: String,
    pub(crate) origin: String,
}

pub(crate) async fn guard(
    State(state): State<GuardState>,
    request: Request,
    next: Next,
) -> Response {
    if !host_is_exact(&request, &state.host) {
        return refused(StatusCode::FORBIDDEN);
    }
    if !origin_is_allowed(&request, &state.origin) {
        return refused(StatusCode::FORBIDDEN);
    }
    if !fetch_site_is_allowed(&request) {
        return refused(StatusCode::FORBIDDEN);
    }
    next.run(request).await
}

fn host_is_exact(request: &Request, expected: &str) -> bool {
    let mut values = request.headers().get_all(HOST).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.as_bytes() == expected.as_bytes(),
        _ => false,
    }
}

fn origin_is_allowed(request: &Request, expected: &str) -> bool {
    let required = request.method() == Method::POST
        || is_websocket(request.headers())
        || request.uri().path().ends_with("/media");
    let mut values = request.headers().get_all(ORIGIN).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.as_bytes() == expected.as_bytes(),
        (None, None) => !required,
        _ => false,
    }
}

fn fetch_site_is_allowed(request: &Request) -> bool {
    let mut values = request.headers().get_all("sec-fetch-site").iter();
    match (values.next(), values.next()) {
        (None, None) => true,
        (Some(value), None) => {
            let value = value.as_bytes();
            value == b"none" || value == b"same-origin"
        }
        _ => false,
    }
}
