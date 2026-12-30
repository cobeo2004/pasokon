//! Workspace synchronization, removal and path resolution.

use std::path::Path;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use pasokon_core::{Binding, CoreError, ErrorCode};

use super::super::body::JsonBody;
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::requests::{
    RemovedBody, SpaceIdMaybe, SyncBody, SyncResponse, WorkspaceInput,
};

pub(super) async fn resolve_binding(input: WorkspaceInput) -> Result<Binding, CoreError> {
    if !Path::new(&input.path).is_absolute() {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "Workspace path must be absolute.",
        ));
    }
    let original = input.path;
    let blocking_path = original.clone();
    let canonical = tokio::task::spawn_blocking(move || std::fs::canonicalize(blocking_path).ok())
        .await
        .ok()
        .flatten()
        .and_then(|path| path.to_str().map(str::to_string));
    let path = match canonical {
        Some(path) => path,
        None => original,
    };
    Ok(Binding {
        workspace_id: input.id,
        name: input.name,
        path,
    })
}

pub(crate) async fn sync_workspaces(
    State(state): State<AppState>,
    JsonBody(body): JsonBody<SyncBody>,
) -> Result<Json<SyncResponse>, ApiError> {
    let hub = Arc::clone(&state.hub);
    let result = spawn_work(async move {
        let mut bindings = Vec::new();
        for input in body.workspaces {
            bindings.push(resolve_binding(input).await?);
        }
        let removed = hub.sync_workspaces(&bindings, body.complete)?;
        Ok(SyncResponse {
            removed: removed.into_iter().map(|id| id.to_string()).collect(),
        })
    })
    .await?;
    Ok(Json(result))
}

pub(crate) async fn remove_workspace(
    State(state): State<AppState>,
    JsonBody(body): JsonBody<RemovedBody>,
) -> Result<Json<SpaceIdMaybe>, ApiError> {
    let hub = Arc::clone(&state.hub);
    let result = spawn_work(async move {
        let removed = hub.workspace_removed(&body.id)?;
        Ok(SpaceIdMaybe {
            space_id: removed.map(|id| id.to_string()),
        })
    })
    .await?;
    Ok(Json(result))
}
