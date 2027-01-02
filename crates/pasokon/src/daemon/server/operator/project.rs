//! Project routes for a person: run, cancel, dismiss, stop and output.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use pasokon_core::{CoreError, ErrorCode};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::super::body::{JsonBody, SpaceIdParam};
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::requests::{Empty, WorkspaceInput};
use super::workspaces::resolve_binding;
use crate::daemon::desktop::project::{self, Accept};
use crate::daemon::hub::PersonWorkspaceNeed;

const WAIT_LIMIT: Duration = Duration::from_secs(4);

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ProjectRunOp {
    Sync,
    Setup,
    Start,
    Stop,
    Cancel,
    Dismiss,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectRunBody {
    op: ProjectRunOp,
    #[serde(default)]
    workspace: Option<WorkspaceInput>,
}

#[derive(Serialize)]
pub(crate) struct ProjectOutput {
    lines: Vec<String>,
    truncated: bool,
}

impl fmt::Debug for ProjectOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectOutput")
            .field("lines", &"[private]")
            .field("truncated", &self.truncated)
            .finish()
    }
}

pub(crate) async fn run_project(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(body): JsonBody<ProjectRunBody>,
) -> Result<Json<Empty>, ApiError> {
    let ProjectRunBody { op, workspace } = body;
    let needs_workspace = matches!(op, ProjectRunOp::Sync | ProjectRunOp::Setup);
    if workspace.is_some() != needs_workspace {
        return Err(ApiError::from_core(invalid_request()));
    }
    match op {
        ProjectRunOp::Stop => {
            let hub = Arc::clone(&state.hub);
            let connections = Arc::clone(&state.connections);
            spawn_work(async move {
                project::person_stop(&hub, &connections, id).await?;
                Ok(Empty {})
            })
            .await?;
            Ok(Json(Empty {}))
        }
        ProjectRunOp::Cancel => {
            state
                .hub
                .project_space_state(id)
                .map_err(ApiError::from_core)?;
            state.hub.project_cancel(id);
            Ok(Json(Empty {}))
        }
        ProjectRunOp::Dismiss => {
            state
                .hub
                .project_space_state(id)
                .map_err(ApiError::from_core)?;
            state.hub.project_dismiss(id);
            Ok(Json(Empty {}))
        }
        ProjectRunOp::Sync | ProjectRunOp::Setup | ProjectRunOp::Start => {
            let input = match workspace {
                Some(input) => Some(resolve_binding(input).await.map_err(ApiError::from_core)?),
                None => None,
            };
            let need = match op {
                ProjectRunOp::Sync => PersonWorkspaceNeed::Sync,
                ProjectRunOp::Setup => PersonWorkspaceNeed::Setup,
                _ => PersonWorkspaceNeed::Start,
            };
            let binding = state
                .hub
                .resolve_person_workspace(id, need, input)
                .map_err(ApiError::from_core)?;
            let (sender, receiver) = oneshot::channel();
            let accept = Accept::new(Some(sender));
            let hub = Arc::clone(&state.hub);
            let connections = Arc::clone(&state.connections);
            tokio::spawn(async move {
                match op {
                    ProjectRunOp::Sync => {
                        project::person_sync(&hub, &connections, id, binding, accept).await;
                    }
                    ProjectRunOp::Setup => {
                        project::person_setup(&hub, &connections, id, binding, accept).await;
                    }
                    ProjectRunOp::Start => {
                        project::person_start(&hub, &connections, id, binding, accept).await;
                    }
                    _ => {}
                }
            });
            match tokio::time::timeout(WAIT_LIMIT, receiver).await {
                Ok(Ok(Ok(()))) => Ok(Json(Empty {})),
                Ok(Ok(Err(error))) => Err(ApiError::from_core(error)),
                Ok(Err(_)) => Err(ApiError::from_core(finish_error())),
                Err(_) => Ok(Json(Empty {})),
            }
        }
    }
}

pub(crate) async fn project_output(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
) -> Result<Json<ProjectOutput>, ApiError> {
    state
        .hub
        .project_space_state(id)
        .map_err(ApiError::from_core)?;
    let output = state.hub.project_output(id);
    Ok(Json(ProjectOutput {
        lines: output.lines,
        truncated: output.truncated,
    }))
}

fn invalid_request() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "The request is not valid.")
}

fn finish_error() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The operation did not finish.")
}
