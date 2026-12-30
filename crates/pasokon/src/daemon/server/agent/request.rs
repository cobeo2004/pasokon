//! Parsing tool requests, validating the agent and keeping caller cancellation.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use pasokon_core::{AgentRef, CoreError, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::super::body::{JsonBody, PathParam};
use super::super::error::ApiError;
use super::super::router::AppState;
use super::dispatch;
use crate::daemon::desktop::{Call, SpaceSpec, invalid_input};

#[derive(Serialize)]
pub(crate) struct ToolResponse {
    result: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ToolBody {
    space: SpaceSpec,
    agent: AgentBody,
    args: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentBody {
    id: String,
    label: String,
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
    JsonBody(body): JsonBody<ToolBody>,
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
        };
        dispatch::run(&call, &name, &body.space, body.args).await
    };
    let result = match tokio::spawn(work).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) if dispatch::is_unknown_tool(&error) => Err(ApiError::unknown_tool()),
        Ok(Err(error)) => Err(ApiError::from_core(error)),
        Err(_) => Err(ApiError::from_core(CoreError::new(
            ErrorCode::BackendFailed,
            "The operation did not finish.",
        ))),
    };
    drop(guard);
    Ok(Json(ToolResponse { result: result? }))
}

fn validate_agent(agent: AgentBody) -> Result<AgentRef, CoreError> {
    let id_count = agent.id.chars().count();
    let id_ok = (1..=128).contains(&id_count)
        && agent
            .id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    let label_count = agent.label.chars().count();
    let label_ok = (1..=80).contains(&label_count)
        && !agent.label.chars().any(char::is_control);
    if !id_ok || !label_ok {
        return Err(invalid_input());
    }
    Ok(AgentRef {
        id: agent.id,
        label: agent.label,
    })
}
