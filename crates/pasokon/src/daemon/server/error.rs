//! HTTP error responses and their status mapping.

use std::future::Future;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use pasokon_core::{CoreError, ErrorCode};
use serde::Serialize;

use crate::daemon::log;

const FALLBACK: &[u8] =
    b"{\"error\":{\"code\":\"backend_failed\",\"message\":\"The request could not be answered.\"}}";

/// An error response with a fixed safe message.
pub(crate) struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    /// Builds an error response from a core error.
    pub(crate) fn from_core(error: CoreError) -> Self {
        Self {
            status: status_for(error.code),
            code: log::code_name(error.code),
            message: error.message,
        }
    }

    /// Refuses a body or query that does not parse.
    pub(crate) fn invalid() -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: log::code_name(ErrorCode::InvalidInput),
            message: "The request is not valid.".to_string(),
        }
    }

    /// Refuses a tool name that does not exist.
    pub(crate) fn unknown_tool() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: log::code_name(ErrorCode::InvalidInput),
            message: "There is no such tool.".to_string(),
        }
    }

    /// Refuses a body above the 256 KiB limit.
    pub(crate) fn too_large() -> Self {
        Self {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            code: log::code_name(ErrorCode::FileTooLarge),
            message: "The request is too large.".to_string(),
        }
    }

    /// Refuses a missing or wrong bearer token.
    pub(crate) fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "unauthorized",
            message: "Unauthorized.".to_string(),
        }
    }

    /// Refuses a wrong Host or any Origin header.
    pub(crate) fn forbidden() -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "forbidden",
            message: "Forbidden.".to_string(),
        }
    }

    /// Refuses a viewer id that is unknown or has ended.
    pub(crate) fn viewer_gone() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: "viewer_gone",
            message: "The picture was closed.".to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        log::refused(self.status.as_u16());
        let envelope = ErrorEnvelope {
            error: ErrorDetail {
                code: self.code,
                message: &self.message,
            },
        };
        let body = match serde_json::to_vec(&envelope) {
            Ok(bytes) => bytes,
            Err(_) => FALLBACK.to_vec(),
        };
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = self.status;
        response
            .headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

pub(crate) async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(crate) async fn not_found() -> Response {
    log::refused(404);
    let mut response = Response::new(Body::from("{}"));
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}

pub(crate) fn server_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The local server could not start.",
    )
}

#[derive(Serialize)]
struct ErrorEnvelope<'a> {
    error: ErrorDetail<'a>,
}

#[derive(Serialize)]
struct ErrorDetail<'a> {
    code: &'a str,
    message: &'a str,
}

/// Runs changing work in its own task and waits for it, so a gone caller changes nothing.
pub(crate) async fn spawn_work<T, F>(work: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: Future<Output = Result<T, CoreError>> + Send + 'static,
{
    match tokio::spawn(work).await {
        Ok(result) => result.map_err(ApiError::from_core),
        Err(_) => Err(ApiError::from_core(CoreError::new(
            ErrorCode::BackendFailed,
            "The operation did not finish.",
        ))),
    }
}

fn status_for(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::InvalidInput => StatusCode::BAD_REQUEST,
        ErrorCode::PathNotAllowed => StatusCode::FORBIDDEN,
        ErrorCode::OriginMismatch => StatusCode::FORBIDDEN,
        ErrorCode::PortBlocked => StatusCode::CONFLICT,
        ErrorCode::SpaceNotFound => StatusCode::NOT_FOUND,
        ErrorCode::FileTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCode::SyncTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCode::BackendFailed => StatusCode::INTERNAL_SERVER_ERROR,
        ErrorCode::SyncFailed => StatusCode::INTERNAL_SERVER_ERROR,
        ErrorCode::ManifestInvalid => StatusCode::BAD_REQUEST,
        _ => StatusCode::CONFLICT,
    }
}
