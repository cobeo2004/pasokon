use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use serde_json::{Value, json};

use super::http;
use super::support::calls::{body, connects, spawn_tool};
use super::support::proxy::ReplyProxy;
use super::support::wait_until;

#[tokio::test]
async fn focus_set_frame_and_launch_wait_for_a_long_type_text() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_replies(false);
    // Slow every input reply so the type_text call keeps the turn.
    let slow = cua_spacesd_client::testing::FaultProxy::start(harness.mock.addr).await;
    let slow_client = SpacesdClient::connect_url(&slow.url(), None)
        .await
        .expect("slow client");
    harness.fake.set_client(id, slow_client);
    slow.set(cua_spacesd_client::testing::Fault::Latency(
        Duration::from_millis(4),
    ));
    let text = "abcdefghij".repeat(300);
    let typing = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "type_text",
        body(&id.to_string(), "a", json!({"text": text})),
    );
    wait_until(
        || async {
            harness
                .observed_keyboard()
                .iter()
                .any(|item| item.contains("Type("))
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let focus = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "focus_window",
        body(&id.to_string(), "a", json!({"windowId": "1:w1"})),
    );
    let frame = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "set_window_frame",
        body(
            &id.to_string(),
            "a",
            json!({"windowId": "1:w1", "x": 1, "y": 2, "width": 30, "height": 40}),
        ),
    );
    let launch = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "launch_app",
        body(&id.to_string(), "a", json!({"name": "chromium"})),
    );
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!focus.is_finished(), "focus_window waited for the turn");
    assert!(!frame.is_finished(), "set_window_frame waited for the turn");
    assert!(!launch.is_finished(), "launch_app waited for the turn");
    let windows = harness
        .mock
        .state
        .observed
        .windows
        .lock()
        .expect("windows lock")
        .clone();
    assert!(
        windows.is_empty(),
        "nothing came between type chunks: {windows:?}"
    );
    let typed = typing.await.expect("typing task");
    assert_eq!(typed.status, 200, "body: {}", typed.text());
    for task in [focus, frame, launch] {
        let response = task.await.expect("turn task");
        assert_eq!(response.status, 200, "body: {}", response.text());
    }
    let windows = harness
        .mock
        .state
        .observed
        .windows
        .lock()
        .expect("windows lock")
        .clone();
    assert_eq!(windows.len(), 3, "{windows:?}");
    assert!(windows.iter().any(|line| line == "activate w1"));
    assert!(windows.iter().any(|line| line == "bounds w1 1,2,30,40"));
    assert!(
        windows
            .iter()
            .any(|line| line.starts_with("launch chromium"))
    );
    let enter = harness
        .observed_keyboard()
        .into_iter()
        .rev()
        .find(|item| item.contains("Type("));
    assert!(enter.is_some());
}

async fn wait_for_turn_cancel(tool: &str, args: Value) {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    let first = harness
        .tool_id("move_mouse", id, json!({"x": 1, "y": 1}))
        .await;
    assert_eq!(first.status, 200, "body: {}", first.text());
    assert_eq!(connects(&harness, id), 1);
    proxy.hold_replies(true);
    let second_turn = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "move_mouse",
        body(&id.to_string(), "agent-a", json!({"x": 2, "y": 2})),
    );
    wait_until(
        || async {
            (harness
                .observed_pointer()
                .iter()
                .filter(|item| item.contains("Move("))
                .count()
                >= 2)
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let payload = body(&id.to_string(), "agent-a", args);
    let bytes = http::encode(
        "POST",
        &format!("/v1/agent/tools/{tool}"),
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(80)).await;
    proxy.drop_next_reply();
    proxy.hold_replies(false);
    let second_response = second_turn.await.expect("second task");
    assert_eq!(
        second_response.status,
        500,
        "body: {}",
        second_response.text()
    );
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(
        connects(&harness, id),
        1,
        "the gone caller left the turn wait without connecting"
    );
}

#[tokio::test]
async fn gone_caller_while_waiting_for_input_turn_does_not_connect() {
    wait_for_turn_cancel("move_mouse", json!({"x": 5, "y": 5})).await;
}

#[tokio::test]
async fn gone_caller_while_waiting_for_change_turn_does_not_connect() {
    wait_for_turn_cancel("focus_window", json!({"windowId": "1:w1"})).await;
}
