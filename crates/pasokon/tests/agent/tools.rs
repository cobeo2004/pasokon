use std::sync::{Arc, Mutex};

use cua_spacesd_client::testing::{MOCK_PNG, MockDriver, MockDriverCall, mock_window};
use pasokon_core::Guest;
use serde_json::{Value, json};

use super::results::check_result;
use super::support::{agent, assert_json, error_body};

fn default_windows_json() -> Value {
    json!([
        {
            "windowId": "1:w1",
            "title": "Terminal",
            "app": "Terminal",
            "pid": 4000,
            "x": 100.0,
            "y": 50.0,
            "width": 800.0,
            "height": 600.0,
            "focused": true,
            "state": "normal"
        },
        {
            "windowId": "1:w2",
            "title": "notes.txt - Editor",
            "app": "Editor",
            "pid": 4000,
            "x": 300.0,
            "y": 200.0,
            "width": 640.0,
            "height": 480.0,
            "focused": false,
            "state": "normal"
        }
    ])
}

fn capture_driver(
    mock: &cua_spacesd_client::testing::MockServer,
    answer: impl Fn(&str, &Value) -> Value + Send + Sync + 'static,
) -> Arc<Mutex<Vec<(String, Value)>>> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&calls);
    let driver: MockDriver = Arc::new(move |call| match call {
        MockDriverCall::Tool(name, args) => {
            let args: Value = serde_json::from_str(&args).expect("driver args JSON");
            recorded
                .lock()
                .expect("calls lock")
                .push((name.clone(), args.clone()));
            Ok(serde_json::to_vec(&answer(&name, &args)).expect("driver answer JSON"))
        }
        MockDriverCall::Sealed(_) => Ok(Vec::new()),
    });
    mock.state.set_driver(driver);
    calls
}

#[tokio::test]
async fn screen_size_windows_and_click_are_exact() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;

    let response = harness.tool_id("get_screen_size", id, json!({})).await;
    assert_json(
        &response,
        200,
        &json!({"result": {"width": 1280.0, "height": 800.0}}),
    );
    check_result("get_screen_size", &response.json()["result"]);

    let response = harness.tool_id("list_windows", id, json!({})).await;
    assert_json(&response, 200, &json!({"result": default_windows_json()}));
    check_result("list_windows", &response.json()["result"]);

    let response = harness
        .tool(
            "click",
            json!({"id": id.to_string()}),
            agent("agent-a", "Agent A"),
            json!({"x": 12.5, "y": 34.0, "button": "right", "count": 2, "modifiers": ["ctrl", "shift"]}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    check_result("click", &response.json()["result"]);
    let pointer = harness.observed_pointer();
    let click = pointer
        .iter()
        .find(|item| item.contains("Click("))
        .expect("click arrived");
    assert!(click.contains("count: 2"), "{click}");
    assert!(click.contains("button: Right"), "{click}");
    assert!(click.contains("modifiers: [Control, Shift]"), "{click}");
    assert_eq!(pointer.len(), 4, "three ups before the click: {pointer:?}");
    let keyboard = harness.observed_keyboard();
    assert_eq!(keyboard.len(), 4, "four modifier ups: {keyboard:?}");

    let response = harness.tool_id("screenshot", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let value = response.json();
    let result = &value["result"];
    check_result("screenshot", result);
    assert_eq!(result["mimeType"], "image/jpeg");
    assert_eq!(result["width"], 1280);
    assert_eq!(result["height"], 800);
    use base64::Engine as _;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(result["image"].as_str().expect("image"))
        .expect("base64");
    assert_eq!(decoded, MOCK_PNG);
    {
        let screenshots = harness
            .mock
            .state
            .observed
            .screenshots
            .lock()
            .expect("screenshots lock");
        let request = screenshots.last().expect("screenshot request");
        assert_eq!(request.format, 2);
        assert_eq!(request.quality, 80);
        assert_eq!(request.max_dimension, 1280);
        assert!(request.include_cursor);
    }

    harness.mock.state.set_windows(vec![mock_window(
        "w9",
        "Only",
        "App",
        (1.0, 2.0, 30.0, 40.0),
    )]);
    let response = harness.tool_id("list_windows", id, json!({})).await;
    assert_json(
        &response,
        200,
        &json!({"result": [{
            "windowId": "1:w9",
            "title": "Only",
            "app": "App",
            "pid": 4000,
            "x": 1.0,
            "y": 2.0,
            "width": 30.0,
            "height": 40.0,
            "focused": false,
            "state": "normal"
        }]}),
    );
}

#[tokio::test]
async fn move_desktop_scroll_type_and_keys_are_exact() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;

    let response = harness
        .tool_id("move_mouse", id, json!({"x": 55.5, "y": 66.5}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    check_result("move_mouse", &response.json()["result"]);
    let pointer = harness.observed_pointer();
    assert!(pointer.last().expect("move").contains("Move("));
    assert!(pointer.last().expect("move").contains("x: 55.5"));

    let response = harness.tool_id("get_desktop_state", id, json!({})).await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "screen": {"width": 1280.0, "height": 800.0},
            "cursor": {"x": 55.5, "y": 66.5},
            "windows": default_windows_json(),
        }}),
    );
    check_result("get_desktop_state", &response.json()["result"]);

    let response = harness
        .tool_id(
            "scroll",
            id,
            json!({"x": 10.0, "y": 20.0, "dx": -3, "dy": 4}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    check_result("scroll", &response.json()["result"]);
    let scroll = harness
        .observed_pointer()
        .into_iter()
        .find(|item| item.contains("Scroll("))
        .expect("scroll arrived");
    assert!(scroll.contains("delta_x: -3.0"), "{scroll}");
    assert!(scroll.contains("delta_y: 4.0"), "{scroll}");
    assert!(scroll.contains("unit: Line"), "{scroll}");

    let text: String = (0..85)
        .map(|index| char::from(b'a' + (index % 26) as u8))
        .collect();
    let response = harness
        .tool_id("type_text", id, json!({"text": text}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    check_result("type_text", &response.json()["result"]);
    let typed: Vec<String> = harness
        .observed_keyboard()
        .into_iter()
        .filter(|item| item.contains("Type("))
        .collect();
    assert_eq!(typed.len(), 3, "{typed:?}");
    let joined: String = typed
        .iter()
        .map(|item| {
            let start = item.find("text: \"").expect("text field") + 7;
            let rest = &item[start..];
            let end = rest.find('"').expect("text end");
            rest[..end].to_string()
        })
        .collect();
    assert_eq!(joined, text);
    assert!(typed[0].contains(&text[..40]));
    assert!(typed[1].contains(&text[40..80]));
    assert!(typed[2].contains(&text[80..]));

    let response = harness
        .tool_id("press_key", id, json!({"key": "enter", "repeat": 2}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    check_result("press_key", &response.json()["result"]);
    let response = harness
        .tool_id(
            "press_key",
            id,
            json!({"key": "a", "modifiers": ["ctrl", "shift"]}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    let keyboard = harness.observed_keyboard();
    let presses: Vec<&String> = keyboard
        .iter()
        .filter(|item| item.contains("Press("))
        .collect();
    assert_eq!(presses.len(), 2, "{presses:?}");
    assert!(presses[0].contains("repeat: 1"));
    let hotkey = keyboard
        .iter()
        .find(|item| item.contains("Hotkey("))
        .expect("hotkey");
    assert!(hotkey.contains("Named(Control)"), "{hotkey}");
    assert!(hotkey.contains("Named(Shift)"), "{hotkey}");
    assert!(hotkey.contains("Named(A)"), "{hotkey}");
}

#[tokio::test]
async fn drag_sends_down_moves_and_up() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let response = harness
        .tool_id(
            "drag",
            id,
            json!({"fromX": 0, "fromY": 0, "toX": 100, "toY": 0, "button": "left"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    let actions: Vec<String> = harness.observed_pointer().into_iter().skip(3).collect();
    assert_eq!(actions.len(), 7, "{actions:?}");
    assert!(actions[0].contains("Down("), "{actions:?}");
    let moves: Vec<&String> = actions
        .iter()
        .filter(|item| item.contains("Move("))
        .collect();
    assert_eq!(moves.len(), 5, "{moves:?}");
    for (move_text, expected) in moves.iter().zip([20.0, 40.0, 60.0, 80.0, 100.0]) {
        assert!(move_text.contains(&format!("x: {expected}")), "{move_text}");
    }
    assert!(actions[6].contains("Up("), "{actions:?}");

    let response = harness
        .tool_id(
            "drag",
            id,
            json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    let long: Vec<String> = harness.observed_pointer().into_iter().skip(3 + 7).collect();
    let moves = long.iter().filter(|item| item.contains("Move(")).count();
    assert_eq!(moves, 40, "{long:?}");
    assert!(long.last().expect("last").contains("Up("));
}

#[tokio::test]
async fn launch_focus_and_set_frame_are_exact() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let response = harness
        .tool_id(
            "launch_app",
            id,
            json!({"name": "chromium", "args": ["--new-window", "http://example.test"]}),
        )
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"pid": 1000, "windows": []}}),
    );
    check_result("launch_app", &response.json()["result"]);
    let response = harness
        .tool_id("focus_window", id, json!({"windowId": "1:w1"}))
        .await;
    let windows = default_windows_json();
    assert_json(
        &response,
        200,
        &json!({"result": windows.get(0).expect("first window")}),
    );
    check_result("focus_window", &response.json()["result"]);
    let response = harness
        .tool_id(
            "set_window_frame",
            id,
            json!({"windowId": "1:w1", "x": 10, "y": 20, "width": 300, "height": 200}),
        )
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "windowId": "1:w1",
            "title": "Terminal",
            "app": "Terminal",
            "pid": 4000,
            "x": 10.0,
            "y": 20.0,
            "width": 300.0,
            "height": 200.0,
            "focused": true,
            "state": "normal"
        }}),
    );
    check_result("set_window_frame", &response.json()["result"]);
    let observed = harness
        .mock
        .state
        .observed
        .windows
        .lock()
        .expect("windows lock")
        .clone();
    assert_eq!(
        observed,
        vec![
            "launch chromium --new-window http://example.test",
            "activate w1",
            "bounds w1 10,20,300,200"
        ]
    );
    let response = harness
        .tool_id("focus_window", id, json!({"windowId": "1:nope"}))
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "That window is not there any more. List the windows again.",
        ),
    );
}

#[tokio::test]
async fn list_apps_uses_driver_and_returns_its_shape() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let calls = capture_driver(&harness.mock, |name, _| {
        assert_eq!(name, "list_apps");
        json!({"apps": [
            {"name": "Firefox", "running": true, "launch_path": "/usr/bin/firefox"},
            {"name": "Terminal", "running": false, "launch_path": null},
            {"name": "Notes", "running": false}
        ]})
    });
    let response = harness.tool_id("list_apps", id, json!({})).await;
    assert_json(
        &response,
        200,
        &json!({"result": [
            {"name": "Firefox", "running": true, "launchPath": "/usr/bin/firefox"},
            {"name": "Terminal", "running": false, "launchPath": null},
            {"name": "Notes", "running": false, "launchPath": null}
        ]}),
    );
    check_result("list_apps", &response.json()["result"]);
    let calls = calls.lock().expect("calls lock").clone();
    assert_eq!(calls, vec![("list_apps".to_string(), json!({}))]);
}

#[tokio::test]
async fn accessibility_tree_resolves_window_number_and_cuts_text() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let mut form = mock_window("w1", "Form", "Fixture", (10.0, 20.0, 300.0, 200.0));
    form.app.as_mut().expect("app").pid = 278;
    harness.mock.state.set_windows(vec![form.clone()]);
    let calls = capture_driver(&harness.mock, |name, args| match name {
        "list_windows" => json!({"windows": [
            {"window_id": 7, "pid": 278, "title": "Other", "bounds": {"x": 0, "y": 0, "width": 1, "height": 1}},
            {"window_id": 9, "pid": 278, "title": "Form", "bounds": {"x": 10, "y": 20, "width": 300, "height": 200}}
        ]}),
        "get_window_state" => {
            assert_eq!(args["window_id"], json!(9));
            json!({"tree_markdown": "[0] window Form\n[1] text_field Name", "element_count": 2, "truncated": false})
        }
        _ => json!({}),
    });
    let response = harness
        .tool_id("get_accessibility_tree", id, json!({"windowId": "1:w1"}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "tree": "[0] window Form\n[1] text_field Name",
            "elementCount": 2,
            "truncated": false,
        }}),
    );
    check_result("get_accessibility_tree", &response.json()["result"]);
    let calls = calls.lock().expect("calls lock").clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], ("list_windows".to_string(), json!({"pid": 278})));
    assert_eq!(calls[1].0, "get_window_state");
    let state_args = &calls[1].1;
    assert_eq!(state_args["pid"], json!(278));
    assert_eq!(state_args["window_id"], json!(9));
    assert_eq!(state_args["include_screenshot"], json!(false));
    assert_eq!(state_args["include_accessibility_tree"], json!(true));
    assert_eq!(state_args["max_elements"], json!(500));

    let mut numbered = mock_window("9", "Form", "Fixture", (10.0, 20.0, 300.0, 200.0));
    numbered.app.as_mut().expect("app").pid = 278;
    harness.mock.state.set_windows(vec![numbered]);
    let calls = capture_driver(&harness.mock, |name, _| match name {
        "list_windows" => json!({"windows": [
            {"window_id": 7, "pid": 278, "title": "Form", "bounds": {"x": 10, "y": 20, "width": 300, "height": 200}},
            {"window_id": 9, "pid": 278, "title": "Other", "bounds": {"x": 0, "y": 0, "width": 1, "height": 1}}
        ]}),
        "get_window_state" => {
            json!({"tree_markdown": "NINE", "element_count": 1, "truncated": false})
        }
        _ => json!({}),
    });
    let response = harness
        .tool_id("get_accessibility_tree", id, json!({"windowId": "1:9"}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"tree": "NINE", "elementCount": 1, "truncated": false}}),
    );
    let calls = calls.lock().expect("calls lock").clone();
    assert_eq!(calls[1].1["window_id"], json!(9));

    let big = format!("{}é{}", "a".repeat(204_799), "tail");
    let calls = capture_driver(&harness.mock, move |name, _| match name {
        "list_windows" => json!({"windows": [
            {"window_id": 9, "pid": 278, "title": "Form", "bounds": {"x": 10, "y": 20, "width": 300, "height": 200}}
        ]}),
        "get_window_state" => {
            json!({"tree_markdown": big.clone(), "element_count": 5, "truncated": false})
        }
        _ => json!({}),
    });
    let response = harness
        .tool_id("get_accessibility_tree", id, json!({"windowId": "1:9"}))
        .await;
    let value = response.json();
    let result = &value["result"];
    assert_eq!(result["truncated"], true);
    assert_eq!(result["elementCount"], 5);
    let tree = result["tree"].as_str().expect("tree");
    assert_eq!(tree.len(), 204_799);
    assert_eq!(tree, "a".repeat(204_799));
    drop(calls);

    let response = harness
        .tool_id("get_accessibility_tree", id, json!({"windowId": "1:gone"}))
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "That window is not there any more. List the windows again.",
        ),
    );

    let _ = capture_driver(&harness.mock, |name, _| match name {
        "list_windows" => json!({"windows": [
            {"window_id": 1, "pid": 278, "title": "Form", "bounds": {"x": 10, "y": 20, "width": 300, "height": 200}},
            {"window_id": 2, "pid": 278, "title": "Form", "bounds": {"x": 10, "y": 20, "width": 300, "height": 200}}
        ]}),
        _ => json!({}),
    });
    let response = harness
        .tool_id("get_accessibility_tree", id, json!({"windowId": "1:9"}))
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "That window is not there any more. List the windows again.",
        ),
    );
}

#[tokio::test]
async fn space_list_and_info_show_workspace_status_and_control() {
    let harness = super::support::start().await;
    let workspace = harness.dir.path().join("ws");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let bound = harness.create_bound("Bound", &workspace).await;
    let (standalone, handle) = harness
        .hub
        .create("Standalone", Guest::Linux, None)
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");
    harness.fake.set_client(standalone, harness.client.clone());
    let mut entries = vec![
        (
            bound.to_string(),
            json!({
                "id": bound.to_string(),
                "name": "Bound",
                "workspace": "Workspace",
                "status": {"kind": "running"},
                "control": "agent",
                "epoch": 1,
            }),
        ),
        (
            standalone.to_string(),
            json!({
                "id": standalone.to_string(),
                "name": "Standalone",
                "workspace": null,
                "status": {"kind": "running"},
                "control": "agent",
                "epoch": 1,
            }),
        ),
    ];
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let expected: Vec<Value> = entries.into_iter().map(|(_, value)| value).collect();
    let response = harness
        .tool(
            "space_list",
            json!({}),
            agent("agent-a", "Agent A"),
            json!({}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"spaces": expected}}));
    check_result("space_list", &response.json()["result"]);
    let response = harness.tool_id("space_info", bound, json!({})).await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "id": bound.to_string(),
            "name": "Bound",
            "workspace": "Workspace",
            "status": {"kind": "running"},
            "control": "agent",
            "epoch": 1,
        }}),
    );
    check_result("space_info", &response.json()["result"]);
}

#[tokio::test]
async fn driver_broken_json_and_missing_fields_are_backend_failed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let raw: MockDriver = Arc::new(|call| match call {
        MockDriverCall::Tool(name, _) if name == "list_apps" => Ok(b"not json".to_vec()),
        MockDriverCall::Tool(name, _) if name == "list_windows" => Ok(json!({"windows": [{
            "window_id": "w1",
            "pid": 4000,
            "title": "Terminal",
            "bounds": {"x": 100, "y": 50, "width": 800, "height": 600}
        }]})
        .to_string()
        .into_bytes()),
        MockDriverCall::Tool(name, _) if name == "get_window_state" => {
            Ok(json!({"element_count": 1}).to_string().into_bytes())
        }
        _ => Ok(b"{}".to_vec()),
    });
    harness.mock.state.set_driver(raw);
    let response = harness.tool_id("list_apps", id, json!({})).await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    let response = harness
        .tool_id("get_accessibility_tree", id, json!({"windowId": "1:w1"}))
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );

    let missing: MockDriver = Arc::new(|_| Ok(json!({}).to_string().into_bytes()));
    harness.mock.state.set_driver(missing);
    let response = harness.tool_id("list_apps", id, json!({})).await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
}
