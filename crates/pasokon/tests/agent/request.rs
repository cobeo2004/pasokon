use serde_json::{Value, json};

use super::support::{agent, assert_json, error_body};

const MISSING: &str = "0000000000000000";
const INVALID: &str = "The request is not valid.";
const NO_COMPUTER: &str =
    "This workspace has no computer. A person can make one in the Pasokon panel in Orca.";

async fn outside(harness: &super::support::Harness, name: &str, args: Value) {
    let response = harness
        .tool(
            name,
            json!({"id": MISSING}),
            agent("agent-a", "Agent A"),
            args,
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
}

async fn inside(harness: &super::support::Harness, name: &str, args: Value) {
    let response = harness
        .tool(
            name,
            json!({"id": MISSING}),
            agent("agent-a", "Agent A"),
            args,
        )
        .await;
    assert_json(
        &response,
        404,
        &error_body("space_not_found", "Space not found."),
    );
}

#[tokio::test]
async fn tokens_unknown_tool_and_unknown_fields_are_refused() {
    let harness = super::support::start().await;
    let body = json!({
        "space": {},
        "agent": {"id": "a", "label": "A"},
        "args": {}
    })
    .to_string();
    let response = harness
        .request_tool("space_list", &harness.op_headers(), &body)
        .await;
    assert_json(&response, 401, &error_body("unauthorized", "Unauthorized."));

    let response = harness
        .request_tool("no_such_tool", &harness.agent_headers(), &body)
        .await;
    assert_json(
        &response,
        404,
        &error_body("invalid_input", "There is no such tool."),
    );

    for bad in [
        json!({"space": {}, "agent": {"id": "a", "label": "A"}, "args": {}, "extra": 1}),
        json!({"space": {"extra": 1}, "agent": {"id": "a", "label": "A"}, "args": {}}),
        json!({"space": {}, "agent": {"id": "a", "label": "A", "extra": 1}, "args": {}}),
        json!({"space": {}, "agent": {"id": "a", "label": "A"}, "args": {"extra": 1}}),
        json!({"space": {}, "agent": {"id": "a", "label": "A"}}),
        json!({"space": {}, "agent": {"id": "a"}, "args": {}}),
        json!({"space": {}, "agent": {"id": "a", "label": "A"}, "args": {"x": 1}}),
    ] {
        let response = harness
            .request_tool(
                "get_screen_size",
                &harness.agent_headers(),
                &bad.to_string(),
            )
            .await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }

    let response = harness
        .request_tool("get_screen_size", &harness.agent_headers(), "{broken")
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
}

#[tokio::test]
async fn agent_id_and_label_limits_are_checked() {
    let harness = super::support::start().await;
    let ok_id = "a".repeat(128);
    let too_long_id = "a".repeat(129);
    let ok_label = "L".repeat(80);
    let too_long_label = "L".repeat(81);
    for (id, label, allowed) in [
        ("a", "L", true),
        ("A-Z_0.9", "Label with spaces", true),
        (ok_id.as_str(), ok_label.as_str(), true),
        ("", "L", false),
        (too_long_id.as_str(), "L", false),
        ("bad/id", "L", false),
        ("bad id", "L", false),
        ("é", "L", false),
        ("a", "", false),
        ("a", too_long_label.as_str(), false),
        ("a", "line\nbreak", false),
        ("a", "tab\there", false),
        ("a", "bell\u{7}", false),
    ] {
        let response = harness
            .tool("space_list", json!({}), agent(id, label), json!({}))
            .await;
        if allowed {
            assert_json(&response, 200, &json!({"result": {"spaces": []}}));
        } else {
            assert_json(&response, 400, &error_body("invalid_input", INVALID));
        }
    }
}

#[tokio::test]
async fn space_resolves_by_id_env_folder_and_symlink() {
    let harness = super::support::start().await;
    let workspace = harness.dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace dir");
    let link = harness.dir.path().join("link");
    std::os::unix::fs::symlink(&workspace, &link).expect("symlink");
    let id = harness.create_bound("Desk", &workspace).await;
    let text = id.to_string();
    for space in [
        json!({"id": text}),
        json!({"env": text}),
        json!({"cwd": workspace.to_string_lossy()}),
        json!({"cwd": link.to_string_lossy()}),
        json!({"id": text, "env": "ignored", "cwd": workspace.to_string_lossy()}),
    ] {
        let response = harness
            .tool("space_info", space, agent("agent-a", "Agent A"), json!({}))
            .await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        assert_eq!(response.json()["result"]["id"], text);
    }
    for space in [
        json!({}),
        json!({"env": MISSING}),
        json!({"cwd": "/nowhere/at/all"}),
    ] {
        let response = harness
            .tool("space_info", space, agent("agent-a", "Agent A"), json!({}))
            .await;
        assert_eq!(response.status, 404, "body: {}", response.text());
        assert_eq!(response.json(), error_body("space_not_found", NO_COMPUTER));
    }
    let response = harness
        .tool(
            "space_info",
            json!({"id": MISSING}),
            agent("agent-a", "Agent A"),
            json!({}),
        )
        .await;
    assert_eq!(response.status, 404, "body: {}", response.text());
    assert_eq!(
        response.json(),
        error_body("space_not_found", "Space not found.")
    );
    let response = harness
        .tool(
            "space_info",
            json!({"cwd": "relative/path"}),
            agent("agent-a", "Agent A"),
            json!({}),
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "The request is not valid."),
    );
}

#[tokio::test]
async fn deleted_env_id_falls_back_to_the_folder_but_explicit_id_does_not() {
    let harness = super::support::start().await;
    let workspace = harness.dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace dir");
    let old_id = harness.create_bound("Old", &workspace).await;
    let old_text = old_id.to_string();
    let deleting = harness.hub.delete(old_id).await.expect("delete starts");
    deleting.wait().await.expect("delete finishes");
    let new_id = harness.create_bound("New", &workspace).await;
    let new_text = new_id.to_string();
    assert_ne!(old_text, new_text);
    let folder = workspace.to_string_lossy().into_owned();

    let response = harness
        .tool(
            "space_info",
            json!({"env": old_text, "cwd": folder}),
            agent("agent-a", "Agent A"),
            json!({}),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["result"]["id"], new_text);

    let response = harness
        .tool(
            "space_info",
            json!({"id": old_text, "cwd": folder}),
            agent("agent-a", "Agent A"),
            json!({}),
        )
        .await;
    assert_eq!(response.status, 404, "body: {}", response.text());
    assert_eq!(
        response.json(),
        error_body("space_not_found", "Space not found.")
    );
}

#[tokio::test]
async fn every_argument_limit_holds_inside_and_outside() {
    let harness = super::support::start().await;
    let modifiers_32: Vec<String> = (0..32).map(|n| format!("arg-{n}")).collect();
    let mut too_many = modifiers_32.clone();
    too_many.push("arg-32".to_string());
    let long_reason = "r".repeat(500);
    let too_long_reason = "r".repeat(501);
    let max_text = "a".repeat(10_000);
    let too_long_text = "a".repeat(10_001);
    let valid = "1:w1";
    for args in [
        json!({"reason": "r", "timeoutSeconds": 1}),
        json!({"reason": long_reason, "timeoutSeconds": 3600}),
    ] {
        inside(&harness, "request_human_takeover", args).await;
    }
    for args in [
        json!({"reason": ""}),
        json!({"reason": too_long_reason}),
        json!({"reason": "   "}),
        json!({"reason": "r", "timeoutSeconds": 0}),
        json!({"reason": "r", "timeoutSeconds": 3601}),
    ] {
        outside(&harness, "request_human_takeover", args).await;
    }
    for wait in [0, 45] {
        inside(&harness, "takeover_status", json!({"waitSeconds": wait})).await;
    }
    outside(&harness, "takeover_status", json!({"waitSeconds": 46})).await;

    inside(
        &harness,
        "launch_app",
        json!({"name": "app", "args": modifiers_32}),
    )
    .await;
    outside(
        &harness,
        "launch_app",
        json!({"name": "app", "args": too_many}),
    )
    .await;

    inside(
        &harness,
        "click",
        json!({"x": 0, "y": 0, "button": "left", "count": 3, "modifiers": ["ctrl", "alt", "shift", "meta"]}),
    )
    .await;
    inside(
        &harness,
        "click",
        json!({"x": 1.5, "y": -2.5, "button": "middle", "count": 1}),
    )
    .await;
    for args in [
        json!({"x": 0, "y": 0, "count": 0}),
        json!({"x": 0, "y": 0, "count": 4}),
        json!({"x": 0, "y": 0, "button": "back"}),
        json!({"x": 0, "y": 0, "modifiers": ["super"]}),
        json!({"x": "x", "y": 0}),
    ] {
        outside(&harness, "click", args).await;
    }
    inside(&harness, "move_mouse", json!({"x": 1.0, "y": 2.0})).await;
    outside(&harness, "move_mouse", json!({"x": 1.0})).await;
    inside(
        &harness,
        "drag",
        json!({"fromX": 0, "fromY": 0, "toX": 1, "toY": 1}),
    )
    .await;
    outside(
        &harness,
        "drag",
        json!({"fromX": 0, "fromY": 0, "toX": 1, "toY": 1, "button": "side"}),
    )
    .await;
    inside(
        &harness,
        "scroll",
        json!({"x": 0, "y": 0, "dx": 100, "dy": -100}),
    )
    .await;
    inside(
        &harness,
        "scroll",
        json!({"x": 0, "y": 0, "dx": -100, "dy": 100}),
    )
    .await;
    outside(
        &harness,
        "scroll",
        json!({"x": 0, "y": 0, "dx": 100.1, "dy": 0}),
    )
    .await;
    outside(
        &harness,
        "scroll",
        json!({"x": 0, "y": 0, "dx": 0, "dy": -100.1}),
    )
    .await;

    inside(&harness, "type_text", json!({"text": "a"})).await;
    inside(&harness, "type_text", json!({"text": max_text})).await;
    outside(&harness, "type_text", json!({"text": ""})).await;
    outside(&harness, "type_text", json!({"text": too_long_text})).await;
    inside(
        &harness,
        "press_key",
        json!({"key": "enter", "modifiers": ["ctrl", "alt", "shift", "meta"], "repeat": 50}),
    )
    .await;
    inside(&harness, "press_key", json!({"key": "a", "repeat": 1})).await;
    for args in [
        json!({"key": "notakey"}),
        json!({"key": "a", "repeat": 0}),
        json!({"key": "a", "repeat": 51}),
        json!({"key": "a", "modifiers": ["super"]}),
    ] {
        outside(&harness, "press_key", args).await;
    }
    inside(
        &harness,
        "get_accessibility_tree",
        json!({"windowId": valid}),
    )
    .await;
    inside(&harness, "focus_window", json!({"windowId": valid})).await;
    inside(
        &harness,
        "set_window_frame",
        json!({"windowId": valid, "x": -1.5, "y": 2.5, "width": 300, "height": 200}),
    )
    .await;
    for name in ["get_accessibility_tree", "focus_window", "set_window_frame"] {
        let mut args = json!({"windowId": "bad"});
        if name == "set_window_frame" {
            args = json!({"windowId": "bad", "x": 0, "y": 0, "width": 1, "height": 1});
        }
        outside(&harness, name, args).await;
    }
}
