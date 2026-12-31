//! The catalog as direct-mode MCP tools, and one call.

use std::sync::Arc;

use rmcp::model::{CallToolResult, ErrorData, Tool, ToolAnnotations};
use rmcp::service::{RequestContext, RoleServer};
use serde_json::Value;

use super::answer;
use super::server::{self, Server};
use crate::catalog::{self, Answer};
use crate::client::limit::tool_limit;

/// Every catalog tool in table order as an MCP tool.
pub fn tools() -> Vec<Tool> {
    let mut tools = Vec::new();
    for name in names() {
        let described = match catalog::describe(name) {
            Ok(Answer::Tool(tool)) => tool,
            _ => continue,
        };
        let schema = match &described.schema {
            Some(Value::Object(map)) => {
                let mut map = map.clone();
                map.entry("type".to_string())
                    .or_insert_with(|| Value::String("object".to_string()));
                map
            }
            _ => continue,
        };
        let mut tool = Tool::new(name, described.description, Arc::new(schema));
        if read_only(name, described.category) {
            tool = tool.with_annotations(ToolAnnotations::new().read_only(true));
        }
        tools.push(tool);
    }
    tools
}

/// Runs one direct-mode call.
pub async fn call(
    server: &Server,
    name: &str,
    arguments: Value,
    context: RequestContext<RoleServer>,
) -> Result<CallToolResult, ErrorData> {
    if !known(name) {
        return Err(ErrorData::invalid_params("There is no such tool.", None));
    }
    let limit = tool_limit(name, &arguments);
    let (cancel, watcher) = server::cancel_on(&context.ct, &server.shutdown);
    if cancel.is_cancelled() {
        watcher.abort();
        return Ok(answer::cancelled());
    }
    let outcome = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        result = server.client.call(name, arguments, limit) => Some(result),
    };
    watcher.abort();
    match outcome {
        Some(Ok(reply)) => Ok(answer::direct(name, reply)),
        Some(Err(error)) => Ok(answer::error_envelope(&error.code, &error.message)),
        None => Ok(answer::cancelled()),
    }
}

fn names() -> Vec<&'static str> {
    match catalog::list() {
        Answer::List { categories } => categories
            .into_iter()
            .flat_map(|category| category.tools)
            .collect(),
        _ => Vec::new(),
    }
}

fn known(name: &str) -> bool {
    names().contains(&name)
}

fn read_only(name: &str, category: &str) -> bool {
    category == "look"
        || matches!(
            name,
            "space_list"
                | "space_info"
                | "takeover_status"
                | "fs_read"
                | "fs_list"
                | "list_windows"
                | "list_apps"
                | "browser_state"
        )
}
