//! Turning a cleaned argument schema into one TypeScript signature line.

use pasokon_core::{CoreError, ErrorCode};
use serde_json::Value;

use super::schema;
use super::tool::ToolInfo;

const SCHEMA_ERROR: &str = "The tool schema could not be read.";

type Fields = Vec<(String, String)>;

/// Writes the TypeScript signature line for one tool, with its extra types first.
pub(crate) fn signature(tool: &ToolInfo) -> Result<String, CoreError> {
    let cleaned = schema::clean(&(tool.schema)());
    let arguments = arguments(&cleaned)?;
    let line = format!(
        "pasokon.{}{}: Promise<{}>",
        camel_case(tool.name),
        arguments,
        tool.result
    );
    if tool.types.is_empty() {
        Ok(line)
    } else {
        Ok(format!("{}\n{}", tool.types, line))
    }
}

fn arguments(schema: &Value) -> Result<String, CoreError> {
    let object = schema.as_object().ok_or_else(schema_error)?;
    let (required, optional) = properties(object)?;
    if required.is_empty() && optional.is_empty() {
        return Ok("()".to_string());
    }
    let body = render_entries(&required, &optional);
    if required.is_empty() {
        Ok(format!("(args?: {{ {body} }})"))
    } else {
        Ok(format!("(args: {{ {body} }})"))
    }
}

fn properties(object: &serde_json::Map<String, Value>) -> Result<(Fields, Fields), CoreError> {
    let mut required = Vec::new();
    let mut optional = Vec::new();
    let Some(properties) = object.get("properties") else {
        return Ok((required, optional));
    };
    let properties = properties.as_object().ok_or_else(schema_error)?;
    let required_names = required_names(object)?;
    for (name, schema) in properties {
        let rendered = type_of(schema)?;
        if required_names.iter().any(|key| key == name) {
            required.push((name.clone(), rendered));
        } else {
            optional.push((name.clone(), rendered));
        }
    }
    required.sort_by(|left, right| left.0.cmp(&right.0));
    optional.sort_by(|left, right| left.0.cmp(&right.0));
    Ok((required, optional))
}

fn required_names(object: &serde_json::Map<String, Value>) -> Result<Vec<String>, CoreError> {
    match object.get("required") {
        None => Ok(Vec::new()),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| value.as_str().map(str::to_string).ok_or_else(schema_error))
            .collect(),
        Some(_) => Err(schema_error()),
    }
}

fn render_entries(required: &[(String, String)], optional: &[(String, String)]) -> String {
    let mut parts = Vec::with_capacity(required.len() + optional.len());
    for (name, rendered) in required {
        parts.push(format!("{name}: {rendered}"));
    }
    for (name, rendered) in optional {
        parts.push(format!("{name}?: {rendered}"));
    }
    parts.join("; ")
}

fn type_of(schema: &Value) -> Result<String, CoreError> {
    let object = schema.as_object().ok_or_else(schema_error)?;
    let kind = object.get("type").and_then(Value::as_str);
    match kind {
        Some("string") => string_type(object),
        Some("number") | Some("integer") => Ok("number".to_string()),
        Some("boolean") => Ok("boolean".to_string()),
        Some("array") => {
            let items = object.get("items").ok_or_else(schema_error)?;
            let inner = type_of(items)?;
            if inner.contains(" | ") && !inner.starts_with('{') && !inner.starts_with('(') {
                Ok(format!("({inner})[]"))
            } else {
                Ok(format!("{inner}[]"))
            }
        }
        Some("object") => {
            let (required, optional) = properties(object)?;
            if required.is_empty() && optional.is_empty() {
                return Ok("{}".to_string());
            }
            Ok(format!("{{ {} }}", render_entries(&required, &optional)))
        }
        _ => Err(schema_error()),
    }
}

fn string_type(object: &serde_json::Map<String, Value>) -> Result<String, CoreError> {
    let Some(enum_values) = object.get("enum") else {
        return Ok("string".to_string());
    };
    let values = enum_values.as_array().ok_or_else(schema_error)?;
    if values.is_empty() {
        return Err(schema_error());
    }
    let mut names = Vec::with_capacity(values.len());
    for value in values {
        let name = value.as_str().ok_or_else(schema_error)?;
        names.push(format!("'{name}'"));
    }
    Ok(names.join(" | "))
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

fn schema_error() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, SCHEMA_ERROR)
}
