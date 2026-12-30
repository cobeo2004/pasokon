//! The per-role Host, Origin and bearer-token middleware.

use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, HOST, ORIGIN};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::error::ApiError;
use crate::daemon::auth::Token;

/// The allowed Host value and the token accepted for one route group.
#[derive(Clone)]
pub(crate) struct GuardState {
    pub(crate) host: String,
    pub(crate) token: Token,
}

pub(crate) async fn guard(
    State(state): State<GuardState>,
    request: Request,
    next: Next,
) -> Response {
    if !host_is_local(&request, &state.host) {
        return ApiError::forbidden().into_response();
    }
    if request.headers().contains_key(ORIGIN) {
        return ApiError::forbidden().into_response();
    }
    if !authorized(&request, &state.token) {
        return ApiError::unauthorized().into_response();
    }
    next.run(request).await
}

fn host_is_local(request: &Request, expected: &str) -> bool {
    let mut values = request.headers().get_all(HOST).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.as_bytes() == expected.as_bytes(),
        _ => false,
    }
}

fn authorized(request: &Request, token: &Token) -> bool {
    let mut values = request.headers().get_all(AUTHORIZATION).iter();
    let value = match (values.next(), values.next()) {
        (Some(value), None) => value,
        _ => return false,
    };
    match value.as_bytes().strip_prefix(b"Bearer ") {
        Some(candidate) => token.matches(candidate),
        None => false,
    }
}
