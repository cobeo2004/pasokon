//! Opening and closing one Mac port for a computer.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;

use super::super::body::{JsonBody, SpaceIdParam};
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::port::PortBody;
use super::super::wire::requests::Empty;

pub(crate) async fn put_port(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(body): JsonBody<PortBody>,
) -> Result<Json<Empty>, ApiError> {
    let hub = Arc::clone(&state.hub);
    spawn_work(async move {
        match body.port {
            Some(port) => hub.open_port(id, port).await?,
            None => hub.close_port(id).await?,
        }
        Ok(Empty {})
    })
    .await?;
    Ok(Json(Empty {}))
}
