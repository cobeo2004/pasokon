//! Scoring tools against a search query.

use pasokon_core::{CoreError, ErrorCode};

use super::schema;
use super::tool::{Category, ToolInfo};
use crate::catalog::camel_case;

const MAX_RESULTS: usize = 10;

pub(super) fn rank<'a>(
    tools: &'a [ToolInfo],
    query: &str,
    filter: Option<Category>,
) -> Result<Vec<&'a ToolInfo>, CoreError> {
    let lower = query.to_lowercase();
    let words = query_words(&lower);
    let mut scored: Vec<(u32, usize, &ToolInfo)> = Vec::new();
    for (index, tool) in tools.iter().enumerate() {
        if filter.is_some_and(|category| tool.category != category) {
            continue;
        }
        let mut points = 0u32;
        let as_name = query_as_name(&lower);
        if as_name == tool.name || as_name == camel_case(tool.name).to_lowercase() {
            points = points.saturating_add(100);
        }
        if !words.is_empty() {
            let property_names = property_names(tool)?;
            for word in &words {
                points = points.saturating_add(word_points(tool, &property_names, word));
            }
        }
        if points > 0 {
            scored.push((points, index, tool));
        }
    }
    scored.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    Ok(scored
        .into_iter()
        .take(MAX_RESULTS)
        .map(|(_, _, tool)| tool)
        .collect())
}

fn query_words(lower: &str) -> Vec<String> {
    let trimmed = lower.trim();
    let mut chars = trimmed.chars();
    if let (Some(only), None) = (chars.next(), chars.next())
        && only.is_alphanumeric()
    {
        return vec![only.to_string()];
    }
    trimmed
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| word.chars().count() > 1)
        .map(str::to_string)
        .collect()
}

fn query_as_name(lower: &str) -> String {
    lower
        .trim()
        .chars()
        .map(|ch| if ch.is_whitespace() { '_' } else { ch })
        .collect()
}

fn word_points(tool: &ToolInfo, properties: &[String], word: &str) -> u32 {
    let mut best = 0u32;
    if tool.name.split('_').any(|part| part == word) {
        best = best.max(10);
    }
    if tool.name.contains(word) {
        best = best.max(5);
    }
    if tool.category.name() == word {
        best = best.max(4);
    }
    if properties.iter().any(|name| name.contains(word)) {
        best = best.max(3);
    }
    if tool.description.to_lowercase().contains(word) {
        best = best.max(2);
    }
    best
}

fn property_names(tool: &ToolInfo) -> Result<Vec<String>, CoreError> {
    let cleaned = schema::clean(&(tool.schema)());
    let Some(properties) = cleaned.get("properties") else {
        return Ok(Vec::new());
    };
    let map = properties.as_object().ok_or_else(|| {
        CoreError::new(
            ErrorCode::InvalidInput,
            "The tool schema could not be read.",
        )
    })?;
    Ok(map.keys().map(|name| name.to_lowercase()).collect())
}
