use serde_json::{Value, json};

use pasokon::catalog::{self, Answer};

const WINDOW_TYPE: &str = "type Window = { windowId: string; title: string; app: string; pid: number; x: number; y: number; width: number; height: number; focused: boolean; state: string }";

fn tool(name: &str) -> catalog::ToolAnswer {
    match catalog::describe(name) {
        Ok(Answer::Tool(tool)) => tool,
        _ => panic!("describe({name}) did not return one tool"),
    }
}

fn expect_signature(name: &str, expected: &str) {
    assert_eq!(tool(name).signature, expected, "{name}");
}

#[test]
fn exact_signatures_match_the_catalog() {
    expect_signature(
        "click",
        "pasokon.click(args: { x: number; y: number; button?: 'left' | 'middle' | 'right'; count?: number; modifiers?: ('ctrl' | 'alt' | 'shift' | 'meta')[] }): Promise<{}>",
    );
    expect_signature(
        "press_key",
        "pasokon.pressKey(args: { key: string; modifiers?: ('ctrl' | 'alt' | 'shift' | 'meta')[]; repeat?: number }): Promise<{}>",
    );
    expect_signature(
        "launch_app",
        &format!(
            "{WINDOW_TYPE}\npasokon.launchApp(args: {{ name: string; args?: string[] }}): Promise<{{ pid: number; windows: Window[] }}>"
        ),
    );
    expect_signature(
        "fs_write",
        "pasokon.fsWrite(args: { content: string; path: string; encoding?: 'utf8' | 'base64' }): Promise<{ size: number }>",
    );
    expect_signature(
        "browser_click",
        "pasokon.browserClick(args?: { button?: 'left' | 'middle' | 'right'; count?: number; selector?: string; tabId?: string; x?: number; y?: number }): Promise<{ x: number; y: number }>",
    );
    expect_signature(
        "screenshot",
        "pasokon.screenshot(): Promise<{ image: string; mimeType: 'image/jpeg'; width: number; height: number }>",
    );
    expect_signature(
        "exec",
        "pasokon.exec(args: { command: string; cwd?: string; timeoutSeconds?: number }): Promise<{ exitCode: number | null; signal: string | null; timedOut: boolean; stdout: string; stderr: string; truncated: boolean; droppedBytes: number }>",
    );
    expect_signature(
        "project_sync",
        "pasokon.projectSync(): Promise<{ path: string; files: number; bytes: number; changed: number; removed: number; skippedSecrets: string[]; skippedLinks: number }>",
    );
}

#[test]
fn cleaned_click_schema_is_written_out_in_full() {
    let schema: Value = tool("click").schema.expect("schema");
    assert_eq!(
        schema,
        json!({
            "additionalProperties": false,
            "properties": {
                "button": {
                    "description": "The mouse button to click, default left",
                    "enum": ["left", "middle", "right"],
                    "type": "string"
                },
                "count": {
                    "description": "How many clicks, 1 to 3, default 1",
                    "maximum": 3,
                    "minimum": 1,
                    "type": "integer"
                },
                "modifiers": {
                    "description": "Modifier keys held during the click: ctrl, alt, shift or meta",
                    "items": {
                        "enum": ["ctrl", "alt", "shift", "meta"],
                        "type": "string"
                    },
                    "type": "array"
                },
                "x": {"description": "The x coordinate in pixels", "type": "number"},
                "y": {"description": "The y coordinate in pixels", "type": "number"}
            },
            "required": ["x", "y"],
            "type": "object"
        })
    );
}

#[test]
fn every_tool_schema_cleans_and_all_35_convert() {
    for info in catalog::table() {
        let tool = tool(info.name);
        let schema = tool.schema.expect("schema");
        assert!(schema.is_object(), "{} schema", info.name);
        assert!(schema.get("$schema").is_none(), "{} $schema", info.name);
        assert!(schema.get("title").is_none(), "{} title", info.name);
        assert!(!tool.signature.is_empty(), "{} signature", info.name);
    }
}
