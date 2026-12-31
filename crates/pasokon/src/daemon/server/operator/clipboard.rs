//! Moving clipboard text between the Mac and a Space for a person.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde::Serialize;

use super::super::body::{JsonBody, SpaceIdParam};
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::requests::EmptyBody;
use crate::daemon::desktop::clipboard;

#[derive(Serialize)]
pub(crate) struct ClipboardAnswer {
    pub bytes: u64,
}

pub(crate) async fn send_clipboard(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(_body): JsonBody<EmptyBody>,
) -> Result<Json<ClipboardAnswer>, ApiError> {
    let hub = Arc::clone(&state.hub);
    let connections = Arc::clone(&state.connections);
    let clipboard = Arc::clone(&state.clipboard);
    let bytes =
        spawn_work(async move { clipboard::send(&hub, &connections, &clipboard, id).await })
            .await?;
    Ok(Json(ClipboardAnswer { bytes }))
}

pub(crate) async fn fetch_clipboard(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(_body): JsonBody<EmptyBody>,
) -> Result<Json<ClipboardAnswer>, ApiError> {
    let hub = Arc::clone(&state.hub);
    let connections = Arc::clone(&state.connections);
    let clipboard = Arc::clone(&state.clipboard);
    let bytes =
        spawn_work(async move { clipboard::fetch(&hub, &connections, &clipboard, id).await })
            .await?;
    Ok(Json(ClipboardAnswer { bytes }))
}
