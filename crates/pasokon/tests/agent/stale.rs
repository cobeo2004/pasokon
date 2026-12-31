use serde_json::json;

use super::support::calls::connects;
use super::support::epoch::{HUMAN, call_tool};
use super::support::{assert_json, error_body};

const DESKTOP_TOOLS: usize = 26;

#[tokio::test]
async fn every_desktop_tool_refuses_a_stale_number_and_reaches_nothing() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let taken = harness.hub.take(id).await.expect("take");
    harness
        .hub
        .hand_back(id, taken.epoch, None)
        .expect("hand back");
    let dir = tempfile::tempdir().expect("temp dir");
    let host = dir.path().join("a.txt");
    std::fs::write(&host, "x").expect("host file");
    let tab = "A".repeat(32);
    let all = [
        ("get_screen_size", json!({})),
        ("screenshot", json!({})),
        ("get_desktop_state", json!({})),
        ("get_accessibility_tree", json!({"windowId": "1:w1"})),
        ("list_windows", json!({})),
        ("list_apps", json!({})),
        ("launch_app", json!({"name": "x"})),
        ("focus_window", json!({"windowId": "1:w1"})),
        (
            "set_window_frame",
            json!({"windowId": "1:w1", "x": 1, "y": 1, "width": 100, "height": 100}),
        ),
        ("click", json!({"x": 1, "y": 1})),
        ("move_mouse", json!({"x": 1, "y": 1})),
        ("drag", json!({"fromX": 1, "fromY": 1, "toX": 2, "toY": 2})),
        ("scroll", json!({"x": 1, "y": 1, "dx": 0, "dy": 1})),
        ("type_text", json!({"text": "a"})),
        ("press_key", json!({"key": "a"})),
        ("exec", json!({"command": "true"})),
        ("browser_open", json!({"url": "https://a.test"})),
        ("browser_state", json!({})),
        ("browser_click", json!({"selector": "#a", "tabId": tab})),
        ("browser_type", json!({"selector": "#a", "text": "a"})),
        ("browser_eval", json!({"script": "1"})),
        ("fs_read", json!({"path": "/a"})),
        ("fs_write", json!({"path": "/a", "content": "a"})),
        ("fs_copy_in", json!({"from": host, "to": "/a"})),
        (
            "fs_copy_out",
            json!({"from": "/a", "to": dir.path().join("b")}),
        ),
        ("fs_list", json!({"path": "/"})),
    ];
    assert_eq!(all.len(), DESKTOP_TOOLS, "every desktop tool is listed");
    let before = connects(&harness, id);
    for (name, args) in all {
        let response = call_tool(&harness, name, id, Some(json!(1)), args).await;
        assert_json(&response, 409, &error_body("human_in_control", HUMAN));
    }
    assert_eq!(
        connects(&harness, id),
        before,
        "a desktop connection was made"
    );
    assert!(
        harness.observed_pointer().is_empty(),
        "pointer reached desktop"
    );
    assert!(
        harness.observed_keyboard().is_empty(),
        "keyboard reached desktop"
    );
    assert!(harness.mock.state.started_processes().is_empty());
    let observed = &harness.mock.state.observed;
    assert!(
        observed.windows.lock().expect("windows lock").is_empty(),
        "window action reached desktop"
    );
    assert!(
        observed
            .accessibility
            .lock()
            .expect("accessibility lock")
            .is_empty(),
        "accessibility action reached desktop"
    );
    assert!(
        observed
            .screenshots
            .lock()
            .expect("screenshots lock")
            .is_empty(),
        "screenshot reached desktop"
    );
}
