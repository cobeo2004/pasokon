//! Agent-facing routes: info and desktop tool calls.

mod dispatch;
mod info;
mod request;
mod spaces;
mod takeover;

pub(crate) use info::info;
pub(crate) use request::{SpaceSpec, call_tool, parse_args, resolve_space};
