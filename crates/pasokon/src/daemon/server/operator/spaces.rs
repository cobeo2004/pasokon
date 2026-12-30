//! Creating Spaces and asking them to run an operation.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use pasokon_core::Guest;

use super::super::body::{JsonBody, SpaceIdParam};
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::requests::{CreateSpaceBody, Empty, RunBody, RunOp, SpaceIdValue};
use super::workspaces::resolve_binding;

pub(crate) async fn create_space(
    State(state): State<AppState>,
    JsonBody(body): JsonBody<CreateSpaceBody>,
) -> Result<Json<SpaceIdValue>, ApiError> {
    let hub = Arc::clone(&state.hub);
    let result = spawn_work(async move {
        let binding = match body.workspace {
            Some(input) => Some(resolve_binding(input).await?),
            None => None,
        };
        let (id, _handle) = hub.create(&body.name, Guest::Linux, binding).await?;
        Ok(SpaceIdValue {
            space_id: id.to_string(),
        })
    })
    .await?;
    Ok(Json(result))
}

pub(crate) async fn run_space(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(body): JsonBody<RunBody>,
) -> Result<Json<Empty>, ApiError> {
    let hub = Arc::clone(&state.hub);
    spawn_work(async move {
        match body.op {
            RunOp::Start | RunOp::Resume => {
                let _ = hub.start(id).await?;
            }
            RunOp::Restart => {
                let _ = hub.restart(id).await?;
            }
            RunOp::Suspend => {
                let _ = hub.pause(id, true).await?;
            }
            RunOp::Stop => {
                let _ = hub.stop(id).await?;
            }
            RunOp::Reset => {
                let _ = hub.reset(id).await?;
            }
            RunOp::Delete => {
                let _ = hub.delete(id).await?;
            }
            RunOp::Keep => hub.keep(id)?,
        }
        Ok(Empty {})
    })
    .await?;
    Ok(Json(Empty {}))
}
