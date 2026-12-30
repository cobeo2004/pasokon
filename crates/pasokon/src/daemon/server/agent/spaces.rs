//! Listing Spaces and reading one Space's control state.

use pasokon_core::{CoreError, ErrorCode, Owner};
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Value, json};

use super::super::wire::snapshot::{StatusWire, status as status_wire};
use crate::daemon::desktop::{Call, SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpaceListArgs {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpaceInfoArgs {}

#[derive(Serialize)]
struct SpaceEntry {
    id: String,
    name: String,
    workspace: Option<String>,
    status: StatusWire,
    control: &'static str,
}

pub(crate) async fn space_list(
    call: &Call,
    _space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _args: SpaceListArgs = parse_args(raw)?;
    let snapshot = call.hub.snapshot();
    let spaces: Vec<SpaceEntry> = snapshot.spaces.iter().map(entry).collect();
    Ok(json!({"spaces": spaces}))
}

pub(crate) async fn space_info(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _args: SpaceInfoArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    let snapshot = call.hub.snapshot();
    let view = snapshot
        .spaces
        .iter()
        .find(|view| view.id == id)
        .ok_or_else(space_not_found)?;
    serde_json::to_value(entry(view)).map_err(|_| invalid())
}

fn entry(view: &crate::daemon::SpaceView) -> SpaceEntry {
    let workspace = view
        .binding
        .as_ref()
        .map(|binding| binding.name.clone());
    let control = match view.lease.owner {
        Owner::Agent => "agent",
        Owner::AgentRequestedHuman => "agent_requested_human",
        Owner::Human => "human",
    };
    SpaceEntry {
        id: view.id.to_string(),
        name: view.name.clone(),
        workspace,
        status: status_wire(&view.status),
        control,
    }
}

fn space_not_found() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")
}

fn invalid() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "The request is not valid.")
}
