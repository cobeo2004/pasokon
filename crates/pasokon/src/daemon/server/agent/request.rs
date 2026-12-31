//! Parsing tool requests, validating the agent and keeping caller cancellation.

use std::path::Path;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use pasokon_core::{AgentRef, CoreError, ErrorCode, SpaceId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::super::body::{PathParam, ToolJsonBody};
use super::super::error::ApiError;
use super::super::paths;
use super::super::router::AppState;
use super::dispatch;
use crate::daemon::desktop::{Call, invalid_input};

#[derive(Serialize)]
pub(crate) struct ToolResponse {
    result: Value,
    #[serde(rename = "noteWaiting", skip_serializing_if = "is_false")]
    note_waiting: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ToolBody {
    space: SpaceSpec,
    agent: AgentBody,
    args: Value,
    #[serde(default)]
    epoch: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentBody {
    id: String,
    label: String,
}

/// How the request names its Space.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpaceSpec {
    #[serde(default)]
    pub(crate) id: Option<String>,
    #[serde(default)]
    pub(crate) env: Option<String>,
    #[serde(default)]
    pub(crate) cwd: Option<String>,
}

pub(crate) fn parse_args<T: DeserializeOwned>(value: Value) -> Result<T, CoreError> {
    serde_json::from_value(value).map_err(|_| invalid_input())
}

pub(crate) async fn resolve_space(call: &Call, spec: &SpaceSpec) -> Result<SpaceId, CoreError> {
    let cwd = match spec.cwd.as_deref() {
        Some(path) => {
            if !Path::new(path).is_absolute() {
                return Err(invalid_input());
            }
            Some(paths::resolve(path.to_string()).await)
        }
        None => None,
    };
    call.hub
        .resolve(spec.id.as_deref(), spec.env.as_deref(), cwd.as_deref())
}

struct CallerGone(CancellationToken);

impl Drop for CallerGone {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub(crate) async fn call_tool(
    State(state): State<AppState>,
    PathParam(name): PathParam,
    ToolJsonBody(body): ToolJsonBody<ToolBody>,
) -> Result<Json<ToolResponse>, ApiError> {
    let agent = validate_agent(body.agent).map_err(ApiError::from_core)?;
    let caller_gone = CancellationToken::new();
    let guard = CallerGone(caller_gone.clone());
    let work_token = caller_gone.clone();
    let hub = Arc::clone(&state.hub);
    let connections = Arc::clone(&state.connections);
    let work = async move {
        let call = Call {
            hub,
            connections,
            agent,
            caller_gone: work_token,
            expected_epoch: body.epoch,
        };
        let result = dispatch::run(&call, &name, &body.space, body.args).await;
        let note_waiting = match &result {
            Ok(_) if checks_note(&name) => match resolve_space(&call, &body.space).await {
                Ok(id) => call.hub.note_waiting(id, &call.agent.id),
                Err(_) => false,
            },
            _ => false,
        };
        (result, note_waiting)
    };
    let (result, note_waiting) = match tokio::spawn(work).await {
        Ok(outcome) => outcome,
        Err(_) => (
            Err(CoreError::new(
                ErrorCode::BackendFailed,
                "The operation did not finish.",
            )),
            false,
        ),
    };
    drop(guard);
    let result = match result {
        Ok(value) => value,
        Err(error) if dispatch::is_unknown_tool(&error) => return Err(ApiError::unknown_tool()),
        Err(error) => return Err(ApiError::from_core(error)),
    };
    Ok(Json(ToolResponse {
        result,
        note_waiting,
    }))
}

fn checks_note(name: &str) -> bool {
    !matches!(
        name,
        "takeover_status" | "request_human_takeover" | "space_list"
    )
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn validate_agent(agent: AgentBody) -> Result<AgentRef, CoreError> {
    let id_count = agent.id.chars().count();
    let id_ok = (1..=128).contains(&id_count)
        && agent
            .id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    let label_count = agent.label.chars().count();
    let label_ok = (1..=80).contains(&label_count) && !agent.label.chars().any(char::is_control);
    if !id_ok || !label_ok {
        return Err(invalid_input());
    }
    Ok(AgentRef {
        id: agent.id,
        label: agent.label,
    })
}
