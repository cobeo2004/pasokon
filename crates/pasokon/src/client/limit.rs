//! Time limits for one daemon tool call.

use std::time::Duration;

use serde_json::Value;

const DEFAULT_TOOL_SECONDS: u64 = 180;
const EXEC_DEFAULT_SECONDS: u32 = 60;
const EXEC_EXTRA_SECONDS: u64 = 120;
const PROJECT_SYNC_SECONDS: u64 = 720;
const PROJECT_SETUP_SECONDS: u64 = 2_400;
const PROJECT_START_SECONDS: u64 = 300;
const MAX_CLIENT_SECONDS: u64 = 86_400;

/// The client time limit for an `exec` call: its own time plus 120 seconds.
pub fn exec_limit(timeout_seconds: Option<u32>) -> Duration {
    let seconds = match timeout_seconds {
        Some(seconds) => seconds,
        None => EXEC_DEFAULT_SECONDS,
    };
    Duration::from_secs(
        u64::from(seconds)
            .saturating_add(EXEC_EXTRA_SECONDS)
            .min(MAX_CLIENT_SECONDS),
    )
}

/// The client time limit for one tool call from its daemon name and arguments.
pub fn tool_limit(name: &str, args: &Value) -> Duration {
    if name == "project_sync" {
        return Duration::from_secs(PROJECT_SYNC_SECONDS);
    }
    if name == "project_setup" {
        return Duration::from_secs(PROJECT_SETUP_SECONDS);
    }
    if name == "project_start" {
        return Duration::from_secs(PROJECT_START_SECONDS);
    }
    if name != "exec" {
        return Duration::from_secs(DEFAULT_TOOL_SECONDS);
    }
    let seconds = match args.get("timeoutSeconds").and_then(Value::as_u64) {
        Some(value) if value <= u64::from(u32::MAX) => Some(value as u32),
        Some(_) => Some(u32::MAX),
        None => None,
    };
    exec_limit(seconds)
}
