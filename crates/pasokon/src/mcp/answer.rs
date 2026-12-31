//! Building CallToolResult from reports, direct answers and errors.

use base64::Engine as _;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{Value, json};

use super::wire::FinalLine;
use crate::client::Answer;
use crate::codemode::{Image, Report};

/// The direct-mode line added when a person left a note waiting.
pub const NOTE_BLOCK: &str = "A person left you a note. Call takeover_status to read it.";

/// One successful text block.
pub fn success_text(text: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(text)])
}

/// One error envelope as text, marked as an error.
pub fn error_envelope(code: &str, message: &str) -> CallToolResult {
    let value = json!({
        "error": {
            "code": code,
            "message": message
        }
    });
    CallToolResult::error(vec![ContentBlock::text(compact(&value))])
}

/// A cancelled request answer.
pub fn cancelled() -> CallToolResult {
    error_envelope("cancelled", "The request was cancelled.")
}

/// The report as compact JSON, then one picture block per attached picture.
pub fn report(report: &Report) -> CallToolResult {
    let text = compact(&report_value(report));
    let mut content = Vec::with_capacity(report.images.len() + 1);
    content.push(ContentBlock::text(text));
    for image in &report.images {
        content.push(image_block(image));
    }
    if report.ok {
        CallToolResult::success(content)
    } else {
        CallToolResult::error(content)
    }
}

/// The report as its compact JSON value, with the same key order as `pasokon run --json`.
pub fn report_value(report: &Report) -> Value {
    match serde_json::to_value(report) {
        Ok(value) => value,
        Err(_) => json!({
            "ok": false,
            "error": {
                "code": "backend_failed",
                "message": "The report could not be written."
            },
            "logs": [],
            "callsMade": 0,
            "images": []
        }),
    }
}

/// The answer from one script child's final line.
pub fn final_line(line: &FinalLine) -> CallToolResult {
    let mut content = Vec::with_capacity(line.images.len() + 1);
    content.push(ContentBlock::text(line.text.clone()));
    for image in &line.images {
        content.push(ContentBlock::image(
            image.data.clone(),
            image.mime_type.clone(),
        ));
    }
    if line.ok {
        CallToolResult::success(content)
    } else {
        CallToolResult::error(content)
    }
}

/// The answer of one direct tool call.
pub fn direct(tool: &str, answer: Answer) -> CallToolResult {
    let mut content = match tool {
        "screenshot" => match screenshot_content(&answer.result) {
            Some(blocks) => blocks,
            None => vec![ContentBlock::text(compact(&answer.result))],
        },
        _ => vec![ContentBlock::text(compact(&answer.result))],
    };
    if answer.note_waiting {
        content.push(ContentBlock::text(NOTE_BLOCK));
    }
    CallToolResult::success(content)
}

/// Compact JSON text with a fixed fallback.
pub fn compact(value: &Value) -> String {
    match serde_json::to_string(value) {
        Ok(text) => text,
        Err(_) => "null".to_string(),
    }
}

fn image_block(image: &Image) -> ContentBlock {
    let data = base64::engine::general_purpose::STANDARD.encode(&image.bytes);
    ContentBlock::image(data, image.mime_type.clone())
}

fn screenshot_content(result: &Value) -> Option<Vec<ContentBlock>> {
    let image = result.get("image")?.as_str()?;
    let mime_type = result.get("mimeType")?.as_str()?;
    let width = result.get("width")?.clone();
    let height = result.get("height")?.clone();
    let size = json!({"width": width, "height": height});
    Some(vec![
        ContentBlock::text(compact(&size)),
        ContentBlock::image(image, mime_type),
    ])
}
