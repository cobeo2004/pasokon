//! The operator route that prepares a one-time external viewer link.

use axum::Json;
use axum::extract::State;
use serde::Serialize;

use super::super::body::{JsonBody, SpaceIdParam};
use super::super::error::ApiError;
use super::super::router::AppState;
use super::super::wire::requests::EmptyBody;
use crate::daemon::external::NONCE_TTL_MS;
use crate::daemon::hub::space_not_running_error;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExternalAnswer {
    pub url: String,
    pub expires_at: u64,
}

pub(crate) async fn prepare_external(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(_empty): JsonBody<EmptyBody>,
) -> Result<Json<ExternalAnswer>, ApiError> {
    state
        .hub
        .refuse_remote_external(id)
        .map_err(ApiError::from_core)?;
    state.hub.viewer_admit(id).map_err(ApiError::from_core)?;
    let Some((_owner, epoch)) = state.hub.lease_now(id) else {
        return Err(ApiError::from_core(space_not_running_error()));
    };
    let now = state.hub.now();
    let expires_at = now.saturating_add(NONCE_TTL_MS);
    let nonce = state
        .connections
        .external()
        .create_nonce(id, epoch, expires_at)
        .map_err(ApiError::from_core)?;
    let url = format!("http://127.0.0.1:{}/x/{}", state.port, nonce);
    Ok(Json(ExternalAnswer { url, expires_at }))
}
