//! The operator route that reads a Space's own console logs.

use axum::Json;
use axum::extract::State;
use serde::Serialize;

use super::super::body::SpaceIdParam;
use super::super::error::ApiError;
use super::super::router::AppState;

#[derive(Serialize)]
pub(crate) struct LogsAnswer {
    pub lines: Vec<String>,
    pub truncated: bool,
}

pub(crate) async fn get_logs(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
) -> Result<Json<LogsAnswer>, ApiError> {
    let logs = state.hub.logs(id).await.map_err(ApiError::from_core)?;
    Ok(Json(LogsAnswer {
        lines: logs.lines,
        truncated: logs.truncated,
    }))
}
