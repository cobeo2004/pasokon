//! The two code-mode tool definitions and every fixed text they use.

use std::sync::Arc;

use rmcp::model::{JsonObject, Tool, ToolAnnotations};
use serde_json::{Value, json};

use crate::catalog::Category;

/// Instructions shown to clients in code mode.
pub const CODE_INSTRUCTIONS: &str = "An isolated desktop computer for this workspace. Use search to find functions, then execute to run JavaScript that calls them.";

/// Instructions shown to clients in direct mode.
pub const DIRECT_INSTRUCTIONS: &str = "An isolated desktop computer for this workspace.";

const SEARCH_DESCRIPTION: &str = "Find the functions a script can call on the desktop computer: windows, mouse, keyboard, screenshots, accessibility tree, browser, shell commands, files, and asking a person for help. Gives TypeScript signatures and examples. An empty query lists every function by category.";

const EXECUTE_DESCRIPTION: &str = "Run plain JavaScript (the body of an async function: `await` and `return` work; no TypeScript, no imports, no network or files of its own) that controls the desktop computer. Look up functions with search first.\n\nA script has: `pasokon.<function>(args)`; `pasokon.attachImage(shot)` to send a screenshot back as a picture (at most 4; a returned screenshot is attached too); `console.log()`; `sleep(ms)`.\n\nDo several steps in one script: look, act, wait, check. A failed call throws an Error with `code`; you may catch it.\n\nIf a person takes control, the script stops for good with `human_in_control`. Look at the desktop again before you go on. For a sign-in, a captcha or a payment, ask a person: `await pasokon.requestHumanTakeover({ reason: '…' })` waits and gives `{ handedBack, humanNote }`.\n\nThe answer is `{ ok, result or error, logs, callsMade, images }`. `noteWaiting: true` means that a person left you a note: read it with `pasokon.takeoverStatus()`.\n\nLimits: 50 calls, 4 at a time, 64 KiB of result and logs. Waiting for a person does not use up the time.\n\nExample: `const s = await pasokon.browserOpen({ url: 'https://example.com' }); await pasokon.attachImage(await pasokon.screenshot()); return s;`";

/// The `search` tool definition.
pub fn search_tool() -> Tool {
    Tool::new("search", SEARCH_DESCRIPTION, Arc::new(search_schema()))
        .with_title("Search computer functions")
        .with_annotations(ToolAnnotations::new().read_only(true).open_world(false))
}

/// The `execute` tool definition.
pub fn execute_tool() -> Tool {
    Tool::new("execute", EXECUTE_DESCRIPTION, Arc::new(execute_schema()))
        .with_title("Run a script on the computer")
        .with_annotations(ToolAnnotations::new().destructive(true).open_world(true))
}

fn search_schema() -> JsonObject {
    let names: Vec<&'static str> = Category::ALL
        .iter()
        .map(|category| category.name())
        .collect();
    let category_description = format!("One of: {}", names.join(", "));
    object(json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Words such as click, browser or read file"
            },
            "category": {
                "type": "string",
                "description": category_description,
                "enum": names
            },
            "includeSchema": {
                "type": "boolean",
                "description": "Also give the JSON schema of the arguments"
            }
        },
        "additionalProperties": false
    }))
}

fn execute_schema() -> JsonObject {
    object(json!({
        "type": "object",
        "properties": {
            "script": {
                "type": "string",
                "description": "The JavaScript to run, at most 64 KiB"
            },
            "timeoutSeconds": {
                "type": "integer",
                "description": "Seconds the script may run, 1 to 300, default 60",
                "minimum": 1,
                "maximum": 300
            }
        },
        "required": ["script"],
        "additionalProperties": false
    }))
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(map) => map,
        _ => JsonObject::new(),
    }
}
