use serde_json::json;

use super::support::{assert_json, error_body};

const INVALID: &str = "The request is not valid.";

#[tokio::test]
async fn wrong_button_modifier_and_encoding_are_still_invalid_input() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    for (name, args) in [
        ("click", json!({"x": 1, "y": 2, "button": "back"})),
        ("click", json!({"x": 1, "y": 2, "modifiers": ["super"]})),
        (
            "drag",
            json!({"fromX": 1, "fromY": 2, "toX": 3, "toY": 4, "button": "side"}),
        ),
        ("press_key", json!({"key": "a", "modifiers": ["super"]})),
        (
            "browser_click",
            json!({"selector": "#go", "button": "back"}),
        ),
        (
            "fs_write",
            json!({"path": "/home/cua/x", "content": "x", "encoding": "utf16"}),
        ),
        ("click", json!({"x": 1, "y": 2, "button": {"left": null}})),
        (
            "click",
            json!({"x": 1, "y": 2, "modifiers": [{"ctrl": null}]}),
        ),
        (
            "drag",
            json!({
                "fromX": 1,
                "fromY": 2,
                "toX": 3,
                "toY": 4,
                "button": {"right": null}
            }),
        ),
        (
            "press_key",
            json!({"key": "a", "modifiers": [{"meta": null}]}),
        ),
        (
            "browser_click",
            json!({"selector": "#go", "button": {"left": null}}),
        ),
        (
            "fs_write",
            json!({
                "path": "/home/cua/x",
                "content": "x",
                "encoding": {"utf8": null}
            }),
        ),
    ] {
        let response = harness.tool_id(name, id, args).await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }
}
