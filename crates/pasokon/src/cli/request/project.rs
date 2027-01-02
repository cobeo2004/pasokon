//! Tool arguments for the project commands.

use serde_json::json;

use super::prepare::{Prepared, simple};
use crate::client::limit;

fn empty(tool: &'static str) -> Prepared {
    let args = json!({});
    let limit = limit::tool_limit(tool, &args);
    simple(tool, args, limit)
}

pub(crate) fn sync_args() -> Prepared {
    empty("project_sync")
}

pub(crate) fn setup_args() -> Prepared {
    empty("project_setup")
}

pub(crate) fn start_args() -> Prepared {
    empty("project_start")
}

pub(crate) fn status_args() -> Prepared {
    empty("project_status")
}

pub(crate) fn stop_args() -> Prepared {
    empty("project_stop")
}
