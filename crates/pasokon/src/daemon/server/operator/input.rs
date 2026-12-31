//! Admitting a person's input for a live viewer.

use axum::Json;
use axum::extract::State;

use super::super::body::{JsonBody, PathParam};
use super::super::error::ApiError;
use super::super::router::AppState;
use super::super::wire::requests::Empty;
use crate::daemon::desktop::person::allowed::Refused;
use crate::daemon::desktop::person::events::InputBody;
use crate::daemon::hub::person::process_input;

pub(crate) async fn person_input(
    State(state): State<AppState>,
    PathParam(viewer_id): PathParam,
    JsonBody(body): JsonBody<InputBody>,
) -> Result<Json<Empty>, ApiError> {
    let Some(space) = state.viewers.space_of(&viewer_id) else {
        return Err(ApiError::viewer_gone());
    };
    if !body.valid() {
        return Err(ApiError::invalid());
    }
    let live = || state.viewers.space_of(&viewer_id) == Some(space);
    process_input(&state.connections, &state.hub, space, body, live)
        .await
        .map_err(|refused| match refused {
            Refused::ViewerGone => ApiError::viewer_gone(),
            Refused::Core(error) => ApiError::from_core(error),
        })?;
    Ok(Json(Empty {}))
}
