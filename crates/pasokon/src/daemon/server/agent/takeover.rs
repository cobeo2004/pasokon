//! Asking a person for help and waiting for control to move.

use pasokon_core::{CoreError, ErrorCode, Private, SpaceId};
use serde::Deserialize;
use serde_json::{Value, json};

use super::request::{SpaceSpec, parse_args, resolve_space};
use crate::daemon::TakeoverState;
use crate::daemon::desktop::{Call, caller_gone_error, invalid_input};

const MAX_STATUS_WAIT_SECONDS: u32 = 45;
const REQUEST_WAIT_MS: u64 = 45_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RequestHumanArgs {
    reason: String,
    #[serde(default)]
    timeout_seconds: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TakeoverStatusArgs {
    #[serde(default)]
    wait_seconds: Option<u32>,
}

pub(crate) async fn request_human_takeover(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: RequestHumanArgs = parse_args(raw)?;
    let reason_len = args.reason.chars().count();
    if reason_len == 0 || reason_len > 500 || args.reason.trim().is_empty() {
        return Err(invalid_input());
    }
    let default_seconds = call.hub.lock().limits.takeover_timeout_s;
    let seconds = match args.timeout_seconds {
        Some(seconds) if !(1..=3600).contains(&seconds) => return Err(invalid_input()),
        Some(seconds) => seconds,
        None => default_seconds,
    };
    let id = resolve_space(call, space).await?;
    call.hub.request_human(
        id,
        call.agent.clone(),
        Private::new(args.reason),
        u64::from(seconds) * 1000,
    )?;
    let state = wait(call, id, REQUEST_WAIT_MS).await?;
    state_value(state)
}

pub(crate) async fn takeover_status(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: TakeoverStatusArgs = parse_args(raw)?;
    let seconds = args.wait_seconds.unwrap_or(MAX_STATUS_WAIT_SECONDS);
    if seconds > MAX_STATUS_WAIT_SECONDS {
        return Err(invalid_input());
    }
    let id = resolve_space(call, space).await?;
    let state = wait(call, id, u64::from(seconds) * 1000).await?;
    state_value(state)
}

/// Stops waiting when the caller leaves, or it would take the person's notes for nobody.
async fn wait(call: &Call, id: SpaceId, wait_ms: u64) -> Result<TakeoverState, CoreError> {
    tokio::select! {
        biased;
        _ = call.caller_gone.cancelled() => Err(caller_gone_error()),
        state = call.hub.takeover_status(id, &call.agent.id, wait_ms) => state,
    }
}

fn state_value(state: TakeoverState) -> Result<Value, CoreError> {
    match state {
        TakeoverState::Waiting { expires_at } => Ok(json!({
            "state": "waiting",
            "next": "A person has been asked. Call takeover_status again to keep waiting.",
            "expiresAt": expires_at,
        })),
        TakeoverState::HumanInControl { timed_out: true } => Err(CoreError::new(
            ErrorCode::TakeoverTimeout,
            "Nobody answered in time. Do not ask again. Try your work again later.",
        )),
        TakeoverState::HumanInControl { timed_out: false } => Ok(json!({
            "state": "human_in_control",
            "next": "A person is in control. Call takeover_status again to wait until they hand back.",
        })),
        TakeoverState::AgentInControl { notes } => {
            let notes: Vec<String> = notes
                .into_iter()
                .map(|note| note.expose().to_string())
                .collect();
            Ok(json!({
                "state": "agent_in_control",
                "next": "You have control. Look at the desktop again before you go on.",
                "notes": notes,
            }))
        }
    }
}
