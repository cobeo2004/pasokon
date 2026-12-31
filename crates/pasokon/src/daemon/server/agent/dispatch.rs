//! The single tool-name dispatch table.

use pasokon_core::{CoreError, ErrorCode};
use serde_json::Value;

use super::request::SpaceSpec;
use super::tools;
use crate::daemon::desktop::Call;

const UNKNOWN_TOOL: &str = "There is no such tool.";

pub(crate) fn unknown_tool() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, UNKNOWN_TOOL)
}

pub(crate) fn is_unknown_tool(error: &CoreError) -> bool {
    error.code == ErrorCode::InvalidInput && error.message == UNKNOWN_TOOL
}

pub(crate) async fn run(
    call: &Call,
    name: &str,
    space: &SpaceSpec,
    args: Value,
) -> Result<Value, CoreError> {
    match tools::find(name) {
        Some(tool) => (tool.run)(call, space, args).await,
        None => Err(unknown_tool()),
    }
}
