//! Installing new limits from the operator.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;

use super::super::body::JsonBody;
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::requests::{Empty, SettingsInput};

pub(crate) async fn put_settings(
    State(state): State<AppState>,
    JsonBody(body): JsonBody<SettingsInput>,
) -> Result<Json<Empty>, ApiError> {
    let hub = Arc::clone(&state.hub);
    spawn_work(async move {
        hub.set_limits(body.to_limits())?;
        Ok(Empty {})
    })
    .await?;
    Ok(Json(Empty {}))
}
