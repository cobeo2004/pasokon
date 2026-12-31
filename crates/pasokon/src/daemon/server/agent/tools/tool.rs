//! One tool table entry: its public metadata and its handler.

use futures_util::future::BoxFuture;
use pasokon_core::CoreError;
use serde_json::Value;

use crate::catalog::ToolInfo;
use crate::daemon::desktop::Call;
use crate::daemon::server::agent::SpaceSpec;

/// The boxed future of one tool handler.
pub(crate) type Handler =
    for<'a> fn(&'a Call, &'a SpaceSpec, Value) -> BoxFuture<'a, Result<Value, CoreError>>;

/// One entry of the daemon tool table.
pub(crate) struct Tool {
    /// The catalog metadata of the tool.
    pub(crate) info: ToolInfo,
    /// The handler that runs it.
    pub(crate) run: Handler,
}
