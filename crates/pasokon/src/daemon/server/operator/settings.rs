//! Installing new limits from the operator.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;

use super::super::body::JsonBody;
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::requests::{Empty, SettingsInput};
use crate::daemon::log;
use crate::daemon::process::mcp_file;

pub(crate) async fn put_settings(
    State(state): State<AppState>,
    JsonBody(body): JsonBody<SettingsInput>,
) -> Result<Json<Empty>, ApiError> {
    let hub = Arc::clone(&state.hub);
    let data_dir = state.data_dir.clone();
    spawn_work(async move {
        let limits = body.to_limits();
        let mode = body.to_mcp_mode()?;
        let changed = hub.set_settings(limits, mode)?;
        if changed && mcp_file::write(&data_dir, mode).is_err() {
            log::mcp_file_failed();
        }
        Ok(Empty {})
    })
    .await?;
    Ok(Json(Empty {}))
}
