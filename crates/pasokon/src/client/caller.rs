//! Who is asking and which Space they mean, with no direct environment reads.

use std::path::Path;

use serde::{Deserialize, Serialize};

const AGENT_ID_MAX: usize = 128;
const AGENT_LABEL_MAX: usize = 80;

/// The agent id and label sent with every tool call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    /// The stable agent id.
    pub id: String,
    /// A short readable label.
    pub label: String,
}

/// How a call names its Space; the daemon picks when parts are absent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    /// An explicit Space id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// A Space id from the environment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// The current folder, resolved by the daemon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

/// Picks the agent id and label from a lookup over environment names.
pub fn agent(lookup: impl Fn(&str) -> Option<String>) -> Agent {
    agent_with_fallback(lookup, "cli")
}

/// Picks the agent id and label from a lookup, using `fallback` when no name gives one.
pub fn agent_with_fallback(
    lookup: impl Fn(&str) -> Option<String>,
    fallback: impl Into<String>,
) -> Agent {
    let id = ["PASOKON_AGENT_ID", "ORCA_AGENT_SESSION_ID"]
        .into_iter()
        .find_map(|name| lookup(name).filter(|value| valid_id(value)))
        .unwrap_or_else(|| fallback.into());
    let label = lookup("PASOKON_AGENT_LABEL")
        .filter(|value| valid_label(value))
        .unwrap_or_else(|| "Agent".to_string());
    Agent { id, label }
}

/// Picks the Space parts from a lookup, an explicit id and the current folder.
pub fn space(
    lookup: impl Fn(&str) -> Option<String>,
    id: Option<&str>,
    cwd: Option<&Path>,
) -> Space {
    Space {
        id: id.map(str::to_string),
        env: lookup("PASOKON_SPACE_ID").filter(|value| !value.is_empty()),
        cwd: cwd.and_then(Path::to_str).map(str::to_string),
    }
}

fn valid_id(value: &str) -> bool {
    let count = value.chars().count();
    (1..=AGENT_ID_MAX).contains(&count)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn valid_label(value: &str) -> bool {
    let count = value.chars().count();
    (1..=AGENT_LABEL_MAX).contains(&count) && !value.chars().any(char::is_control)
}
