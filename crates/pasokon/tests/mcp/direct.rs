use std::time::{Duration, Instant};

use base64::Engine as _;
use cua_spacesd_client::pb;
use cua_spacesd_client::testing::MOCK_PNG;
use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::harness::{self, Harness};
use super::prepared::{Prepared, Reply, ok_result, request_json};
use super::support::{Env, code, direct};
use super::wait::wait_until;

async fn desk() -> (Harness, SpaceId, Env) {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    (harness, id, env)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn click_reaches_the_desktop_and_screenshot_is_an_image_block() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = direct(&env, Some(&space)).await;
    let click = wire.call_tool("click", json!({"x": 123, "y": 456})).await;
    assert_eq!(click["result"]["isError"], json!(false), "{click}");
    assert_eq!(click["result"]["content"][0]["text"], json!("{}"));
    wait_until(
        || async {
            harness
                .observed_pointer()
                .iter()
                .any(|item| item.contains("Click("))
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let info_id = wire.next_id();
    wire.send_request(info_id, "tools/call", json!({"name": "space_info"}))
        .await;
    let info = wire.read_until_id(info_id, Duration::from_secs(5)).await;
    assert_eq!(info["result"]["isError"], json!(false), "{info}");

    let shot = wire.call_tool("screenshot", json!({})).await;
    assert_eq!(shot["result"]["isError"], json!(false), "{shot}");
    let content = shot["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 2, "{shot}");
    let size: Value =
        serde_json::from_str(content[0]["text"].as_str().expect("size")).expect("size JSON");
    assert!(size["width"].is_number(), "{size}");
    assert!(size["height"].is_number(), "{size}");
    assert!(!content[0]["text"].as_str().expect("size").contains("image"));
    let expected = base64::engine::general_purpose::STANDARD.encode(MOCK_PNG);
    assert_eq!(content[1]["type"], json!("image"));
    assert_eq!(content[1]["data"], json!(expected));
    assert_eq!(content[1]["mimeType"], json!("image/jpeg"));

    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daemon_error_is_a_tool_error_and_unknown_names_are_protocol_errors() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = direct(&env, Some(&space)).await;
    let bad = wire.call_tool("click", json!({})).await;
    assert!(bad.get("error").is_none(), "{bad}");
    assert_eq!(bad["result"]["isError"], json!(true), "{bad}");
    let content = bad["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{bad}");
    let body: Value =
        serde_json::from_str(content[0]["text"].as_str().expect("error")).expect("error JSON");
    assert_eq!(
        body,
        json!({"error": {"code": "invalid_input", "message": "The request is not valid."}})
    );
    let missing = wire.call_tool("no_such_tool", json!({})).await;
    assert_eq!(missing["error"]["code"], json!(-32602), "{missing}");
    assert_eq!(
        missing["error"]["message"],
        json!("There is no such tool."),
        "{missing}"
    );
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;

    let code_env = Env::new();
    let mut code_wire = code(&code_env, None).await;
    let unknown = code_wire.call_tool("browser_open", json!({})).await;
    assert_eq!(unknown["error"]["code"], json!(-32602), "{unknown}");
    assert_eq!(
        unknown["error"]["message"],
        json!("There is no such tool."),
        "{unknown}"
    );
    code_wire.close_stdin().await;
    let _ = code_wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_servers_are_two_agents_and_the_space_comes_from_the_start_folder() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"spaces": []})))).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "secret-token");
    let mut first = direct(&env, None).await;
    let answer = first.call_tool("space_list", json!({})).await;
    assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    let first_pid = first.pid();
    first.close_stdin().await;
    let _ = first.wait_exit(Duration::from_secs(3)).await;

    let mut second = direct(&env, None).await;
    let answer = second.call_tool("space_list", json!({})).await;
    assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    let second_pid = second.pid();
    second.close_stdin().await;
    let _ = second.wait_exit(Duration::from_secs(3)).await;

    let requests = server.requests();
    assert_eq!(requests.len(), 2, "requests: {}", requests.len());
    let bodies: Vec<Value> = requests.iter().map(|raw| request_json(raw)).collect();
    let first_id = format!("mcp-{first_pid}");
    let second_id = format!("mcp-{second_pid}");
    assert_eq!(bodies[0]["agent"]["id"], json!(first_id));
    assert_eq!(bodies[1]["agent"]["id"], json!(second_id));
    assert_ne!(first_id, second_id);
    assert_eq!(bodies[0]["agent"]["label"], json!("Agent"));
    assert_eq!(bodies[0]["space"]["cwd"], json!(env.cwd.to_string_lossy()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_a_direct_exec_call_drops_it_and_kills_the_command() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = direct(&env, Some(&space)).await;
    let request_id = wire.next_id();
    let params = json!({
        "name": "exec",
        "arguments": {"command": "sleep 300000", "timeoutSeconds": 600}
    });
    wire.send_request(request_id, "tools/call", params).await;
    wait_until(
        || async {
            (harness.mock.state.last_pid().is_some()
                && !harness.mock.state.started_processes().is_empty())
            .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let pid = harness.mock.state.last_pid().expect("pid");
    wire.notify(
        "notifications/cancelled",
        Some(json!({"requestId": request_id, "reason": "direct cancel"})),
    )
    .await;
    wait_until(
        || async {
            harness
                .mock
                .state
                .signals()
                .contains(&(pid, pb::Signal::Kill as i32, true))
                .then_some(())
        },
        Duration::from_secs(2),
    )
    .await;
    let deadline = Instant::now() + Duration::from_millis(350);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match wire.read_message(remaining).await {
            Some(message) => assert_ne!(
                message["id"].as_i64(),
                Some(request_id),
                "an answer came for the cancelled id: {message}"
            ),
            None => break,
        }
    }
    let next = wire.call_tool("space_info", json!({})).await;
    assert_eq!(next["result"]["isError"], json!(false), "{next}");
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}
