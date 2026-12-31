use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use serde_json::json;

use super::http;
use super::support::calls::{body, wait_killed, wait_pid};
use super::support::proxy::ReplyProxy;

#[tokio::test]
async fn caller_gone_after_start_published_kills_by_tag() {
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
    let pid = wait_pid(&harness).await;
    proxy.hold_replies(false);
    tokio::time::sleep(Duration::from_millis(120)).await;
    proxy.clear_captured();
    drop(stream);
    wait_killed(&harness, pid).await;
    let tag = harness.mock.state.started_processes()[0].tag.clone();
    assert!(!tag.is_empty());
    let captured = proxy.captured();
    assert!(!captured.is_empty(), "a signal request went out");
    assert!(
        captured.windows(tag.len()).any(|w| w == tag.as_bytes()),
        "the signal request carried the tag"
    );
}
