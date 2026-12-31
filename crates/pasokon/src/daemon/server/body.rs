//! Safe request extractors that never expose parser text.

use std::convert::Infallible;

use axum::extract::{FromRequest, FromRequestParts, Path, Request};
use axum::http::request::Parts;
use futures_util::StreamExt;
use pasokon_core::SpaceId;
use serde::de::DeserializeOwned;

use super::error::ApiError;

pub(crate) const MAX_BODY_BYTES: usize = 256 * 1024;
pub(crate) const MAX_TOOL_BODY_BYTES: usize = 6 * 1024 * 1024 + 256 * 1024;

/// A JSON body parsed with our own fixed error messages.
pub(crate) struct JsonBody<T>(pub T);

impl<T, S> FromRequest<S> for JsonBody<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, _state: &S) -> Result<Self, Self::Rejection> {
        parse_body(request, MAX_BODY_BYTES).await.map(Self)
    }
}

/// A JSON body on the agent tool route, up to 6 MiB and 256 KiB.
pub(crate) struct ToolJsonBody<T>(pub T);

impl<T, S> FromRequest<S> for ToolJsonBody<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, _state: &S) -> Result<Self, Self::Rejection> {
        parse_body(request, MAX_TOOL_BODY_BYTES).await.map(Self)
    }
}

async fn parse_body<T: DeserializeOwned>(request: Request, limit: usize) -> Result<T, ApiError> {
    let mut stream = request.into_body().into_data_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| ApiError::invalid())?;
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err(ApiError::too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice::<T>(&bytes).map_err(|_| ApiError::invalid())
}

/// One path segment as text, with any extractor failure mapped to invalid_input.
pub(crate) struct PathParam(pub String);

impl<S> FromRequestParts<S> for PathParam
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Path::<String>::from_request_parts(parts, state).await {
            Ok(Path(value)) => Ok(Self(value)),
            Err(_) => Err(ApiError::invalid()),
        }
    }
}

/// One path segment parsed as a Space id.
pub(crate) struct SpaceIdParam(pub SpaceId);

impl<S> FromRequestParts<S> for SpaceIdParam
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let PathParam(value) = PathParam::from_request_parts(parts, state).await?;
        SpaceId::parse(&value)
            .map(Self)
            .map_err(ApiError::from_core)
    }
}

/// The raw query string, if any.
pub(crate) struct QueryString(pub Option<String>);

impl<S> FromRequestParts<S> for QueryString
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(parts.uri.query().map(str::to_string)))
    }
}
