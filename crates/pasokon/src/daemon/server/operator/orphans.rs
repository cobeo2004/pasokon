//! Reattaching, stopping and deleting orphan runtimes.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;

use super::super::body::{JsonBody, PathParam};
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::requests::{OrphanRunBody, SpaceIdMaybe};

enum Action {
    Reattach(String),
    Stop,
    Delete,
}

pub(crate) async fn run_orphan(
    State(state): State<AppState>,
    PathParam(runtime_id): PathParam,
    JsonBody(body): JsonBody<OrphanRunBody>,
) -> Result<Json<SpaceIdMaybe>, ApiError> {
    let action = match body.op.as_str() {
        "reattach" => match body.name {
            Some(name) => Action::Reattach(name),
            None => return Err(ApiError::invalid()),
        },
        "stop" => {
            if body.name.is_some() {
                return Err(ApiError::invalid());
            }
            Action::Stop
        }
        "delete" => {
            if body.name.is_some() {
                return Err(ApiError::invalid());
            }
            Action::Delete
        }
        _ => return Err(ApiError::invalid()),
    };
    let hub = Arc::clone(&state.hub);
    let result = spawn_work(async move {
        let space_id = match action {
            Action::Reattach(name) => Some(hub.attach(&runtime_id, &name)?.to_string()),
            Action::Stop => {
                hub.stop_orphan(&runtime_id).await?;
                None
            }
            Action::Delete => {
                hub.delete_orphan(&runtime_id).await?;
                None
            }
        };
        Ok(SpaceIdMaybe { space_id })
    })
    .await?;
    Ok(Json(result))
}
