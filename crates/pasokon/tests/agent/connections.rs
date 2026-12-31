use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use serde_json::json;

use super::support::calls::{body, connects, spawn_tool};
use super::support::proxy::ReplyProxy;
use super::support::{agent, assert_json, error_body, wait_until};

#[tokio::test]
async fn waiting_input_after_timeout_uses_the_new_connection() {
    let harness = super::support::start_with_timeouts(
        Duration::from_millis(300),
        Duration::from_millis(500),
        Duration::from_millis(200),
    )
    .await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    let response = harness
        .tool(
            "move_mouse",
            json!({"id": id.to_string()}),
            agent("a", "Agent"),
            json!({"x": 1, "y": 1}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(connects(&harness, id), 1);
    let before = harness.observed_pointer().len();
    proxy.hold_replies(true);
    let one = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "move_mouse",
        body(&id.to_string(), "a", json!({"x": 5, "y": 5})),
    );
    wait_until(
        || async { (harness.observed_pointer().len() > before).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
    let two = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "move_mouse",
        body(&id.to_string(), "a", json!({"x": 6, "y": 6})),
    );
    let one_response = one.await.expect("first task");
    assert_json(
        &one_response,
        500,
        &error_body("backend_failed", "The desktop did not answer in time."),
    );
    proxy.hold_replies(false);
    let two_response = tokio::time::timeout(Duration::from_secs(2), two)
        .await
        .expect("second ends")
        .expect("second task");
    assert_eq!(two_response.status, 200, "body: {}", two_response.text());
    assert_eq!(connects(&harness, id), 2);
}

#[tokio::test]
async fn late_failure_on_old_connection_keeps_new_cache_entry() {
    let harness = super::support::start_with_timeouts(
        Duration::from_millis(800),
        Duration::from_millis(800),
        Duration::from_millis(200),
    )
    .await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    let response = harness.tool_id("list_windows", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(connects(&harness, id), 1);
    proxy.hold_replies(true);
    let one = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "list_windows",
        body(&id.to_string(), "a", json!({})),
    );
    tokio::time::sleep(Duration::from_millis(400)).await;
    let two = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "list_windows",
        body(&id.to_string(), "a", json!({})),
    );
    let one_response = one.await.expect("first task");
    assert_json(
        &one_response,
        500,
        &error_body("backend_failed", "The desktop did not answer in time."),
    );
    harness.fake.set_client(id, harness.client.clone());
    let response = harness.tool_id("list_windows", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let cached_connects = connects(&harness, id);
    let two_response = two.await.expect("second task");
    assert_json(
        &two_response,
        500,
        &error_body("backend_failed", "The desktop did not answer in time."),
    );
    let response = harness.tool_id("list_windows", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(
        connects(&harness, id),
        cached_connects,
        "the new connection stays cached"
    );
}
