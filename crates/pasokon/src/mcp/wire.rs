//! JSON line types shared by the MCP server and its script child.

use serde::{Deserialize, Serialize};

use crate::client::{Agent, Space};

/// The one line the server writes to the child's stdin.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScriptLine {
    pub agent: Agent,
    pub space: Space,
    pub script: String,
    pub timeout_seconds: u64,
}

/// One picture in the child's final line.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WireImage {
    pub mime_type: String,
    pub data: String,
}

/// The child's notification that a person was asked for control.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaitingLine {
    pub waiting: bool,
}

/// The child's final line with the report text and pictures.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FinalLine {
    pub ok: bool,
    pub text: String,
    pub images: Vec<WireImage>,
}

/// One line written by a script child.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChildLine {
    Waiting(WaitingLine),
    Final(FinalLine),
}
