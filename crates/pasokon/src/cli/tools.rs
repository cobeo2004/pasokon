//! The `pasokon tools` commands, which need no daemon or runtime.

use std::process::ExitCode;

use pasokon_core::CoreError;

use super::args::{ToolsArgs, ToolsCommand};
use super::output;
use crate::catalog::{self, Answer, CategoryAnswer, ToolAnswer};
use crate::client::ClientError;
use crate::daemon::log::code_name;

pub(super) fn run(args: &ToolsArgs, json: bool) -> ExitCode {
    let result: Result<Answer, CoreError> = match &args.command {
        ToolsCommand::List => Ok(catalog::list()),
        ToolsCommand::Search(search) => {
            let query = search.words.join(" ");
            catalog::search(&query, search.category.as_deref(), search.schema)
        }
        ToolsCommand::Describe(describe) => catalog::describe(&describe.name),
    };
    match result {
        Ok(answer) => print_answer(&answer, json),
        Err(error) => report_core_error(&error, json),
    }
}

fn print_answer(answer: &Answer, json: bool) -> ExitCode {
    if json {
        return match serde_json::to_value(answer) {
            Ok(value) => match output::json_line(&value) {
                Ok(()) => ExitCode::SUCCESS,
                Err(()) => ExitCode::from(1),
            },
            Err(_) => report_client_error(&client_error("The answer could not be printed."), json),
        };
    }
    let text = match text_answer(answer) {
        Ok(text) => text,
        Err(error) => return report_client_error(&error, false),
    };
    match output::stdout_bytes(text.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(()) => ExitCode::from(1),
    }
}

fn text_answer(answer: &Answer) -> Result<String, ClientError> {
    match answer {
        Answer::List { categories } => Ok(list_text(categories)),
        Answer::Search { tools, categories } => {
            if tools.is_empty()
                && let Some(categories) = categories
            {
                return Ok(format!(
                    "No tool matches. These exist:\n{}",
                    list_text(categories)
                ));
            }
            tools_text(tools)
        }
        Answer::Tool(tool) => tools_text(std::slice::from_ref(tool)),
    }
}

fn list_text(categories: &[CategoryAnswer]) -> String {
    let mut text = String::new();
    for category in categories {
        text.push_str(category.name);
        text.push_str("   ");
        text.push_str(&category.tools.join(", "));
        text.push('\n');
    }
    text
}

fn tools_text(tools: &[ToolAnswer]) -> Result<String, ClientError> {
    let mut parts = Vec::with_capacity(tools.len());
    for tool in tools {
        parts.push(tool_text(tool)?);
    }
    let mut text = parts.join("\n\n");
    if !text.is_empty() {
        text.push('\n');
    }
    Ok(text)
}

fn tool_text(tool: &ToolAnswer) -> Result<String, ClientError> {
    let mut lines = Vec::new();
    lines.push(format!(
        "{} ({}): {}",
        tool.name, tool.category, tool.description
    ));
    for line in tool.signature.lines() {
        lines.push(format!("  {line}"));
    }
    lines.push(format!("  {}", tool.example));
    if let Some(schema) = &tool.schema {
        let pretty = serde_json::to_string_pretty(schema)
            .map_err(|_| client_error("The answer could not be printed."))?;
        for line in pretty.lines() {
            lines.push(format!("  {line}"));
        }
    }
    Ok(lines.join("\n"))
}

fn report_core_error(error: &CoreError, json: bool) -> ExitCode {
    let error = ClientError::new(code_name(error.code), error.message.clone());
    report_client_error(&error, json)
}

fn report_client_error(error: &ClientError, json: bool) -> ExitCode {
    if json {
        let _ = output::error_json(error);
    } else {
        output::error_text(error);
    }
    ExitCode::from(1)
}

fn client_error(message: &str) -> ClientError {
    ClientError::new("backend_failed", message)
}
