//! Arguments and answer text of the code-mode `search` tool.

use rmcp::model::CallToolResult;
use serde::Deserialize;
use serde_json::Value;

use super::answer;
use crate::catalog::{self, Answer, CategoryAnswer, ToolAnswer, camel_case};
use crate::daemon::log::code_name;

/// The fixed error message for wrong `search` arguments.
pub const ARGUMENTS_MESSAGE: &str = "The arguments are query, category and includeSchema.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SearchArgs {
    #[serde(default)]
    query: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    include_schema: bool,
}

/// Runs one `search` call.
pub fn call(arguments: Value) -> CallToolResult {
    let args: SearchArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(_) => return answer::error_envelope("invalid_input", ARGUMENTS_MESSAGE),
    };
    match catalog::search(&args.query, args.category.as_deref(), args.include_schema) {
        Ok(result) => answer::success_text(text(&result)),
        Err(error) => answer::error_envelope(code_name(error.code), &error.message),
    }
}

fn text(answer: &Answer) -> String {
    match answer {
        Answer::List { categories } => list(categories),
        Answer::Search { tools, categories } => {
            if tools.is_empty() {
                let listing = match categories {
                    Some(categories) => list(categories),
                    None => String::new(),
                };
                format!("No tool matches. These exist:\n{listing}")
            } else {
                tools_text(tools)
            }
        }
        Answer::Tool(tool) => tools_text(std::slice::from_ref(tool)),
    }
}

fn list(categories: &[CategoryAnswer]) -> String {
    let mut lines = Vec::with_capacity(categories.len() + 1);
    for category in categories {
        let names: Vec<String> = category.tools.iter().map(|name| camel_case(name)).collect();
        lines.push(format!("{}: {}", category.name, names.join(", ")));
    }
    lines.push("Search for a name to see its arguments.".to_string());
    lines.join("\n")
}

fn tools_text(tools: &[ToolAnswer]) -> String {
    let mut type_lines: Vec<String> = Vec::new();
    let mut blocks: Vec<String> = Vec::new();
    for tool in tools {
        let mut signature_lines: Vec<&str> = Vec::new();
        for line in tool.signature.lines() {
            if line.starts_with("type ") {
                if !type_lines.iter().any(|known| known == line) {
                    type_lines.push(line.to_string());
                }
            } else {
                signature_lines.push(line);
            }
        }
        let mut block = String::new();
        block.push_str("// ");
        block.push_str(tool.description);
        block.push('\n');
        block.push_str(&signature_lines.join("\n"));
        block.push_str("\n// Example: ");
        block.push_str(tool.example);
        if let Some(schema) = &tool.schema {
            block.push_str("\n// Schema: ");
            block.push_str(&answer::compact(schema));
        }
        blocks.push(block);
    }
    let mut out = String::new();
    if !type_lines.is_empty() {
        out.push_str(&type_lines.join("\n"));
        out.push_str("\n\n");
    }
    out.push_str(&blocks.join("\n\n"));
    out
}
