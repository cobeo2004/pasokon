use std::time::{Duration, Instant};

use cua_spacesd_client::SpacesdClient;
use cua_spacesd_client::pb;
use serde_json::json;

use super::results::check_result;
use super::support::calls::{body, spawn_tool, started_count, wait_pid};
use super::support::proxy::ReplyProxy;
use super::support::{agent, assert_json, error_body, wait_until};

const INVALID: &str = "The request is not valid.";
const MISSING: &str = "0000000000000000";

#[tokio::test]
async fn exec_exit_code_and_arguments_are_exact() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness.client.make_dir("/tmp").await.expect("tmp dir");
    let response = harness
        .tool_id(
            "exec",
            id,
            json!({"command": "echo hello", "cwd": "/tmp", "timeoutSeconds": 5}),
        )
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "exitCode": 0,
            "signal": null,
            "timedOut": false,
            "stdout": "hello\n",
            "stderr": "",
            "truncated": false,
            "droppedBytes": 0,
        }}),
    );
    check_result("exec", &response.json()["result"]);
    let started = harness.mock.state.started_processes();
    assert_eq!(started.len(), 1);
    let request = &started[0];
    let config = request.config.as_ref().expect("config");
    assert_eq!(config.command, "/bin/sh");
    assert_eq!(config.args, vec!["-c", "echo hello"]);
    assert_eq!(config.cwd, "/tmp");
    assert_eq!(config.timeout.as_ref().map(|t| t.seconds), Some(5));
    assert_eq!(config.user, "");
    assert!(request.kill_on_disconnect);
    assert!(!request.tag.is_empty());
    assert_eq!(
        harness
            .mock
            .state
            .sudo_runs
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );

    let response = harness
        .tool_id("exec", id, json!({"command": "exit 7"}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "exitCode": 7,
            "signal": null,
            "timedOut": false,
            "stdout": "",
            "stderr": "failed\n",
            "truncated": false,
            "droppedBytes": 0,
        }}),
    );
    let config = harness.mock.state.started_processes()[1]
        .config
        .clone()
        .expect("config");
    assert_eq!(config.cwd, "/home/cua");
    assert_eq!(config.timeout.as_ref().map(|t| t.seconds), Some(60));
}

#[tokio::test]
async fn exec_arguments_limits_inside_and_outside() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let too_long = "a".repeat(32_769);
    let max_cwd = format!("/{}", "c".repeat(4_095));
    let too_long_cwd = format!("/{}", "c".repeat(4_096));
    let response = harness.tool_id("exec", id, json!({"command": "a"})).await;
    assert_eq!(response.status, 500, "body: {}", response.text());
    harness.client.make_dir("/tmp").await.expect("tmp dir");
    harness.client.make_dir(&max_cwd).await.expect("max cwd");
    for args in [
        json!({"command": format!("echo {}", "a".repeat(32_763))}),
        json!({"command": "echo ok", "cwd": max_cwd}),
        json!({"command": "echo ok", "cwd": "/tmp", "timeoutSeconds": 1}),
        json!({"command": "echo ok", "timeoutSeconds": 600}),
    ] {
        let response = harness.tool_id("exec", id, args).await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        assert_eq!(response.json()["result"]["exitCode"], 0);
    }
    for args in [
        json!({"command": ""}),
        json!({"command": too_long}),
        json!({"command": "a", "cwd": "relative"}),
        json!({"command": "a", "cwd": too_long_cwd}),
        json!({"command": "a", "cwd": "/tmp/\u{0}x"}),
        json!({"command": "a", "timeoutSeconds": 0}),
        json!({"command": "a", "timeoutSeconds": 601}),
        json!({"command": "a", "timeoutSeconds": 5.5}),
        json!({"command": "a", "secret": true}),
    ] {
        let response = harness.tool_id("exec", id, args).await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }
    let before = started_count(&harness);
    let response = harness
        .tool(
            "exec",
            json!({"id": MISSING}),
            agent("agent-a", "Agent A"),
            json!({"command": "echo hi"}),
        )
        .await;
    assert_json(
        &response,
        404,
        &error_body("space_not_found", "Space not found."),
    );
    assert_eq!(started_count(&harness), before);
}

#[tokio::test]
async fn exec_signal_and_timeout_are_results() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "exec",
        body(
            &id.to_string(),
            "agent-a",
            json!({"command": "sleep 300000", "timeoutSeconds": 600}),
        ),
    );
    let pid = wait_pid(&harness).await;
    harness
        .client
        .signal_group(cua_spacesd_client::ProcessRef::Pid(pid), pb::Signal::Kill)
        .await
        .expect("signal");
    let response = task.await.expect("task");
    assert_json(
        &response,
        200,
        &json!({"result": {
            "exitCode": null,
            "signal": "KILL",
            "timedOut": false,
            "stdout": "",
            "stderr": "",
            "truncated": false,
            "droppedBytes": 0,
        }}),
    );
    let started = Instant::now();
    let response = harness
        .tool_id(
            "exec",
            id,
            json!({"command": "sleep 5000", "timeoutSeconds": 1}),
        )
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "exitCode": null,
            "signal": "KILL",
            "timedOut": true,
            "stdout": "",
            "stderr": "",
            "truncated": false,
            "droppedBytes": 0,
        }}),
    );
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn exec_cwd_missing_or_file_is_refused_without_starting() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let before = started_count(&harness);
    let response = harness
        .tool_id(
            "exec",
            id,
            json!({"command": "echo hi", "cwd": "/home/cua/missing-dir"}),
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
    harness
        .mock
        .state
        .put_file("/home/cua/plain.txt", b"x".to_vec());
    let response = harness
        .tool_id(
            "exec",
            id,
            json!({"command": "echo hi", "cwd": "/home/cua/plain.txt"}),
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "That is not a folder."),
    );
    assert_eq!(started_count(&harness), before, "no command started");
}

#[tokio::test]
async fn exec_caller_leaves_during_cwd_stat_starts_no_command() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness.client.make_dir("/tmp").await.expect("tmp dir");
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request(b"/tmp");
    let payload = body(
        &id.to_string(),
        "agent-a",
        json!({"command": "echo hi", "cwd": "/tmp"}),
    );
    let bytes = super::http::encode(
        "POST",
        "/v1/agent/tools/exec",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = super::http::open_and_send(harness.port(), &bytes).await;
    wait_until(
        || async {
            (!harness
                .mock
                .state
                .observed
                .run_as_of("Stat", "/tmp")
                .is_empty())
            .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(80)).await;
    proxy.hold_replies(false);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(started_count(&harness), 0, "no command started");
}
