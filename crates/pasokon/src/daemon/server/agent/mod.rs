//! Agent-facing routes: info and desktop tool calls.

mod dispatch;
mod info;
mod request;
mod spaces;
mod takeover;
mod tools;

pub(crate) use info::info;
pub(crate) use request::{SpaceSpec, call_tool, parse_args, resolve_space};

/// Copies the plain metadata of every daemon tool, for the catalog.
pub(crate) fn tool_infos() -> Vec<crate::catalog::ToolInfo> {
    tools::infos()
}
