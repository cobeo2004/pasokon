//! Listing, searching and describing tools from the one tool table.

use pasokon_core::{CoreError, ErrorCode};
use serde::Serialize;
use serde_json::Value;

use super::rank;
use super::schema;
use super::signature;
use super::tool::{Category, ToolInfo};

const MAX_QUERY_CHARS: usize = 200;

/// One category and its tool names in table order.
#[derive(Serialize, PartialEq, Eq)]
pub struct CategoryAnswer {
    /// The category name.
    pub name: &'static str,
    /// The tool names in table order.
    pub tools: Vec<&'static str>,
}

/// One tool as shown by search or describe.
#[derive(Serialize)]
pub struct ToolAnswer {
    /// The daemon tool name.
    pub name: &'static str,
    /// The category name.
    pub category: &'static str,
    /// One plain sentence describing the tool.
    pub description: &'static str,
    /// The TypeScript signature line.
    pub signature: String,
    /// One line of JavaScript showing a call.
    pub example: &'static str,
    /// The cleaned argument schema, when asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
}

/// The one answer type for list, search and describe.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Answer {
    /// A category listing.
    List {
        /// The categories in table order.
        categories: Vec<CategoryAnswer>,
    },
    /// Found tools, with categories when nothing matched.
    Search {
        /// The matching tools in ranked order.
        tools: Vec<ToolAnswer>,
        /// Every category, only when nothing matched.
        #[serde(skip_serializing_if = "Option::is_none")]
        categories: Option<Vec<CategoryAnswer>>,
    },
    /// One described tool.
    Tool(ToolAnswer),
}

/// Lists every category and its tool names.
pub fn list() -> Answer {
    Answer::List {
        categories: categories(),
    }
}

/// Searches tools by words with an optional category and schema.
pub fn search(
    query: &str,
    category: Option<&str>,
    include_schema: bool,
) -> Result<Answer, CoreError> {
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "The query is too long.",
        ));
    }
    let filter = match category {
        Some(name) => Some(Category::parse(name).ok_or_else(unknown_category)?),
        None => None,
    };
    let tools = table();
    let blank = query.trim().is_empty();
    if blank && filter.is_none() {
        return Ok(list());
    }
    if blank {
        let hits: Vec<ToolAnswer> = tools
            .iter()
            .filter(|tool| Some(tool.category) == filter)
            .map(|tool| answer(tool, include_schema))
            .collect::<Result<_, _>>()?;
        return Ok(Answer::Search {
            tools: hits,
            categories: None,
        });
    }
    let scored = rank::rank(&tools, query, filter)?;
    if scored.is_empty() {
        return Ok(Answer::Search {
            tools: Vec::new(),
            categories: Some(categories()),
        });
    }
    let hits = scored
        .into_iter()
        .map(|tool| answer(tool, include_schema))
        .collect::<Result<_, _>>()?;
    Ok(Answer::Search {
        tools: hits,
        categories: None,
    })
}

/// Describes one tool by snake case, kebab case or camelCase name.
pub fn describe(name: &str) -> Result<Answer, CoreError> {
    let tool = table()
        .into_iter()
        .find(|tool| matches_name(tool, name))
        .ok_or_else(unknown_tool)?;
    Ok(Answer::Tool(answer(&tool, true)?))
}

/// The one tool table, for tests.
#[cfg(feature = "testing")]
pub fn table() -> Vec<ToolInfo> {
    crate::daemon::server::agent::tool_infos()
}

#[cfg(not(feature = "testing"))]
fn table() -> Vec<ToolInfo> {
    crate::daemon::server::agent::tool_infos()
}

fn categories() -> Vec<CategoryAnswer> {
    let tools = table();
    Category::ALL
        .into_iter()
        .map(|category| CategoryAnswer {
            name: category.name(),
            tools: tools
                .iter()
                .filter(|tool| tool.category == category)
                .map(|tool| tool.name)
                .collect(),
        })
        .collect()
}

fn answer(tool: &ToolInfo, include_schema: bool) -> Result<ToolAnswer, CoreError> {
    Ok(ToolAnswer {
        name: tool.name,
        category: tool.category.name(),
        description: tool.description,
        signature: signature::signature(tool)?,
        example: tool.example,
        schema: include_schema.then(|| schema::clean(&(tool.schema)())),
    })
}

fn matches_name(tool: &ToolInfo, name: &str) -> bool {
    if tool.name == name || tool.name.replace('_', "-") == name {
        return true;
    }
    camel_case(tool.name) == name
}

fn camel_case(name: &str) -> String {
    let mut result = String::new();
    for (index, part) in name.split('_').enumerate() {
        if index == 0 {
            result.push_str(part);
        } else {
            let mut chars = part.chars();
            if let Some(first) = chars.next() {
                result.extend(first.to_uppercase());
                result.push_str(chars.as_str());
            }
        }
    }
    result
}

fn unknown_category() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "There is no such category.")
}

fn unknown_tool() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "There is no such tool.")
}
