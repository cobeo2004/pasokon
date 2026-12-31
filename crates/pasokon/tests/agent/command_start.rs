use std::time::{Duration, Instant};

use cua_spacesd_client::SpacesdClient;
use serde_json::json;

use super::http;
use super::support::calls::{
    body, connects, killed, spawn_tool, start_under_way, started_count, wait_killed,
};
use super::support::proxy::ReplyProxy;
use super::support::{assert_json, error_body, wait_until};

#[tokio::test]
async fn exec_take_pause_close_during_start_kill_what_was_started() {
    for mode in ["take", "pause", "close"] {
        let harness = super::support::start().await;
        let id = harness.create_space("Desk").await;
        let proxy = ReplyProxy::start(harness.mock.addr).await;
        let client = SpacesdClient::connect_url(&proxy.url(), None)
            .await
            .expect("proxy client");
        harness.fake.set_client(id, client);
        proxy.hold_after_request(b"sleep 300000");
        let (task, pid) = start_under_way(&harness, id).await;
        let expected = match mode {
            "take" => {
                let started = Instant::now();
                let take = harness
                    .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
                    .await;
                assert_eq!(take.status, 200, "body: {}", take.text());
                assert!(
                    started.elapsed() < Duration::from_millis(500),
                    "take took {:?}",
                    started.elapsed()
                );
                error_body("human_in_control", "Human is in control.")
            }
            "pause" => {
                harness
                    .hub
                    .pause(id, false)
                    .await
                    .expect("pause starts")
                    .wait()
                    .await
                    .expect("pause finishes");
                error_body("space_not_running", "The space is not running.")
            }
            _ => {
                harness.hub.close(Duration::from_secs(2)).await;
                error_body("daemon_not_running", "pasokon is closing.")
            }
        };
        let response = task.await.expect("task");
        assert_json(&response, 409, &expected);
        assert!(
            !killed(&harness, pid),
            "no pid was known before the start returned"
        );
        proxy.hold_replies(false);
        wait_killed(&harness, pid).await;
        assert!(harness.mock.state.process_end(pid).is_some());
    }
}

#[tokio::test]
async fn exec_caller_gone_during_start_kills_what_was_started() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request(b"sleep 300000");
    let payload = body(
        &id.to_string(),
        "agent-a",
        json!({"command": "sleep 300000", "timeoutSeconds": 600}),
    );
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/exec",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    wait_until(
        || async {
            (started_count(&harness) > 0 && harness.mock.state.last_pid().is_some()).then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let pid = harness.mock.state.last_pid().expect("pid");
    drop(stream);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(!killed(&harness, pid));
    proxy.hold_replies(false);
    wait_killed(&harness, pid).await;
}

#[tokio::test]
async fn two_execs_of_one_agent_and_a_click_run_side_by_side() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let first = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "exec",
        body(
            &id.to_string(),
            "agent-a",
            json!({"command": "sleep 120", "timeoutSeconds": 5}),
        ),
    );
    let second = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "exec",
        body(
            &id.to_string(),
            "agent-a",
            json!({"command": "sleep 120", "timeoutSeconds": 5}),
        ),
    );
    wait_until(
        || async { (started_count(&harness) >= 2).then_some(()) },
        Duration::from_millis(100),
    )
    .await;
    assert!(!first.is_finished());
    assert!(!second.is_finished());
    let one = first.await.expect("first");
    let two = second.await.expect("second");
    assert_eq!(one.status, 200, "body: {}", one.text());
    assert_eq!(two.status, 200, "body: {}", two.text());
    assert_eq!(one.json()["result"]["exitCode"], 0);
    assert_eq!(two.json()["result"]["exitCode"], 0);

    let running = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "exec",
        body(
            &id.to_string(),
            "agent-a",
            json!({"command": "sleep 300", "timeoutSeconds": 5}),
        ),
    );
    wait_until(
        || async { (started_count(&harness) >= 3).then_some(()) },
        Duration::from_secs(2),
    )
    .await;
    let started = Instant::now();
    let clicked = harness.tool_id("click", id, json!({"x": 5, "y": 6})).await;
    assert_json(&clicked, 200, &json!({"result": {}}));
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "click did not wait for exec"
    );
    assert!(!running.is_finished(), "exec was still running");
    let response = running.await.expect("running");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(
        harness
            .observed_pointer()
            .iter()
            .any(|item| item.contains("Click("))
    );
}

#[tokio::test]
async fn exec_start_without_reply_times_out_and_reconnects() {
    let harness = super::support::start_with_timeouts(
        Duration::from_millis(300),
        Duration::from_millis(500),
        Duration::from_secs(5),
    )
    .await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request(b"sleep 300000");
    let started = Instant::now();
    let response = tokio::time::timeout(
        Duration::from_secs(3),
        harness.tool_id(
            "exec",
            id,
            json!({"command": "sleep 300000", "timeoutSeconds": 600}),
        ),
    )
    .await
    .expect("start timeout stays bounded");
    assert!(started.elapsed() < Duration::from_millis(1_500));
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop did not answer in time."),
    );
    assert_eq!(connects(&harness, id), 1);
    let pid = harness.mock.state.last_pid().expect("start reached mock");
    wait_killed(&harness, pid).await;
    proxy.hold_replies(false);
    let response = harness.tool_id("get_screen_size", id, json!({})).await;
    assert_eq!(response.status, 200);
    assert_eq!(connects(&harness, id), 2);
}

#[tokio::test]
async fn exec_start_transport_error_kills_by_tag() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.drop_next_reply();
    let response = harness
        .tool_id(
            "exec",
            id,
            json!({"command": "sleep 300000", "timeoutSeconds": 600}),
        )
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    let pid = harness.mock.state.last_pid().expect("start reached mock");
    wait_killed(&harness, pid).await;
}
