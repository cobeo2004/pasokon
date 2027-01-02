//! Tool arguments for the project commands.

use serde_json::json;

use super::prepare::{Prepared, simple};
use crate::client::limit;

pub(crate) fn sync_args() -> Prepared {
    let args = json!({});
    let limit = limit::tool_limit("project_sync", &args);
    simple("project_sync", args, limit)
}
