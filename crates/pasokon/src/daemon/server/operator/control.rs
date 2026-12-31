//! Taking control for a person and handing it back.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use pasokon_core::{CoreError, ErrorCode, MAX_NOTE_CHARS, Private, SpaceId};

use super::super::body::{JsonBody, SpaceIdParam};
use super::super::error::{ApiError, spawn_work};
use super::super::router::AppState;
use super::super::wire::lease::{self, LeaseWire};
use super::super::wire::requests::{
    EmptyBody, HandBackBody, LeaseResponse, StartError, TakeResponse,
};
use crate::daemon::Hub;
use crate::daemon::log;

pub(crate) async fn take_control(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(_empty): JsonBody<EmptyBody>,
) -> Result<Json<TakeResponse>, ApiError> {
    let hub = Arc::clone(&state.hub);
    let result = spawn_work(async move {
        let outcome = hub.take(id).await?;
        let lease = lease_for(&hub, id)?;
        Ok(TakeResponse {
            lease,
            saved: outcome.saved,
            start_error: outcome.start_error.map(|error| StartError {
                code: log::code_name(error.code),
                message: error.message,
            }),
        })
    })
    .await?;
    Ok(Json(result))
}

pub(crate) async fn hand_back_control(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(body): JsonBody<HandBackBody>,
) -> Result<Json<LeaseResponse>, ApiError> {
    let hub = Arc::clone(&state.hub);
    if body.note.chars().count() > MAX_NOTE_CHARS {
        return Err(ApiError::from_core(CoreError::new(
            ErrorCode::InvalidInput,
            "Note must be at most 2000 characters.",
        )));
    }
    let note = if body.note.is_empty() {
        None
    } else {
        Some(Private::new(body.note))
    };
    let epoch = body.epoch;
    let connections = Arc::clone(&state.connections);
    let result = spawn_work(async move {
        let _returned =
            crate::daemon::hub::person::release_and_hand_back(&hub, &connections, id, epoch, note)
                .await?;
        let lease = lease_for(&hub, id)?;
        Ok(LeaseResponse { lease })
    })
    .await?;
    Ok(Json(result))
}

fn lease_for(hub: &Hub, id: SpaceId) -> Result<LeaseWire, CoreError> {
    let snapshot = hub.snapshot();
    match snapshot.spaces.into_iter().find(|space| space.id == id) {
        Some(space) => Ok(lease::from_view(&space.lease)),
        None => Err(CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")),
    }
}
