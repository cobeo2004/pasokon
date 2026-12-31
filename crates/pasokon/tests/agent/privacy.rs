use std::process::Command;
use std::sync::Arc;

use cua_spacesd_client::testing::{MockDriver, MockDriverCall, mock_window};
use serde_json::json;

use super::support::{agent, assert_json, error_body};

const SECRET: &str = "s3cr3tword";
const INVALID: &str = "The request is not valid.";

#[test]
fn secrets_never_reach_errors_or_stderr() {
    if std::env::var_os("PASOKON_PRIVACY_CHILD").is_some() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(child_body());
        return;
    }
    let executable = std::env::current_exe().expect("current test binary");
    let output = Command::new(executable)
        .arg("--exact")
        .arg("privacy::secrets_never_reach_errors_or_stderr")
        .arg("--nocapture")
        .env("PASOKON_PRIVACY_CHILD", "1")
        .output()
        .expect("run child test");
    assert!(
        output.status.success(),
        "child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stderr).contains(SECRET));
    assert!(!String::from_utf8_lossy(&output.stdout).contains(SECRET));
}

async fn child_body() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let id_text = id.to_string();
    let check = |response: &super::http::Response| {
        assert!(
            !response.text().contains(SECRET),
            "body: {}",
            response.text()
        );
    };

    let broken =
        format!(r#"{{"space":{{}},"agent":{{"id":"a","label":"A"}},"args":{{"secret":"{SECRET}""#);
    let response = harness
        .request_tool("click", &harness.agent_headers(), &broken)
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);

    let unknown_field = json!({
        "space": {},
        "agent": {"id": "a", "label": "A"},
        "args": {"secret": SECRET}
    })
    .to_string();
    let response = harness
        .request_tool("get_screen_size", &harness.agent_headers(), &unknown_field)
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);

    let reason = format!("{SECRET}{}", "r".repeat(501));
    let response = harness
        .tool_id("request_human_takeover", id, json!({"reason": reason}))
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);

    let text = format!("{SECRET}{}", "a".repeat(10_001));
    let response = harness
        .tool_id("type_text", id, json!({"text": text}))
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);

    let response = harness
        .tool_id("type_text", id, json!({"text": SECRET}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    check(&response);

    let title = format!("Title {SECRET}");
    let mut window = mock_window("w1", &title, "App", (1.0, 2.0, 30.0, 40.0));
    window.app.as_mut().expect("app").pid = 278;
    harness.mock.state.set_windows(vec![window]);
    let driver_title = title.clone();
    let driver: MockDriver = Arc::new(move |call| match call {
        MockDriverCall::Tool(name, _) if name == "list_windows" => {
            let value = json!({"windows": [
                {"window_id": 1, "pid": 278, "title": driver_title.clone(), "bounds": {"x": 1, "y": 2, "width": 30, "height": 40}},
                {"window_id": 2, "pid": 278, "title": driver_title.clone(), "bounds": {"x": 1, "y": 2, "width": 30, "height": 40}}
            ]});
            Ok(serde_json::to_vec(&value).expect("json"))
        }
        _ => Ok(b"{}".to_vec()),
    });
    harness.mock.state.set_driver(driver);
    let response = harness
        .tool_id("get_accessibility_tree", id, json!({"windowId": "1:w1"}))
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "That window is not there any more. List the windows again.",
        ),
    );
    check(&response);

    let response = harness
        .tool_id(
            "focus_window",
            id,
            json!({"windowId": format!("1:{SECRET}")}),
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "That window is not there any more. List the windows again.",
        ),
    );
    check(&response);

    let response = harness
        .tool(
            "move_mouse",
            json!({"id": id_text}),
            agent("agent-a", "Agent A"),
            json!({"x": 1, "y": 2, "secret": SECRET}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);
    let response = harness
        .tool_id("exec", id, json!({"command": format!("echo {SECRET}")}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["result"]["stdout"], format!("{SECRET}\n"));
    let response = harness
        .tool_id("exec", id, json!({"command": SECRET}))
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    check(&response);

    let response = harness
        .tool_id(
            "exec",
            id,
            json!({"command": "echo hi", "cwd": format!("/{SECRET}")}),
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "There is no such file or folder on the desktop.",
        ),
    );
    check(&response);

    let response = harness
        .tool_id(
            "fs_read",
            id,
            json!({"path": format!("/home/cua/{SECRET}")}),
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "There is no such file or folder on the desktop.",
        ),
    );
    check(&response);

    let response = harness
        .tool_id(
            "fs_list",
            id,
            json!({"path": format!("/home/cua/{SECRET}")}),
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "There is no such file or folder on the desktop.",
        ),
    );
    check(&response);

    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": format!("/home/cua/{SECRET}"), "content": SECRET, "encoding": "base16"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);

    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": SECRET, "to": "/home/cua/x"}),
        )
        .await;
    assert_json(
        &response,
        403,
        &error_body("path_not_allowed", "That path is outside the workspace."),
    );
    check(&response);

    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": format!("/home/cua/{SECRET}"), "to": SECRET}),
        )
        .await;
    assert_json(
        &response,
        403,
        &error_body("path_not_allowed", "That path is outside the workspace."),
    );
    check(&response);

    let response = harness
        .tool_id(
            "browser_open",
            id,
            json!({"url": format!("ftp://{SECRET}")}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);
    let response = harness
        .tool_id(
            "browser_eval",
            id,
            json!({"script": format!("{SECRET}{}", "a".repeat(32_769))}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);
    let response = harness
        .tool_id(
            "browser_click",
            id,
            json!({"selector": format!("#{SECRET}"), "extra": SECRET}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    check(&response);
}
