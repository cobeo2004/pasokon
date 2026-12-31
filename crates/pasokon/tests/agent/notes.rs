use std::time::Duration;

use pasokon_core::{AgentRef, Private};
use serde_json::json;

use super::http;
use super::support::calls::body;
use super::support::{agent, wait_until};

#[tokio::test]
async fn gone_caller_during_takeover_status_keeps_the_note() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .hub
        .request_human(
            id,
            AgentRef {
                id: "a".to_string(),
                label: "A".to_string(),
            },
            Private::new("help"),
            600_000,
        )
        .expect("request human");
    let payload = body(&id.to_string(), "a", json!({"waitSeconds": 45}));
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/takeover_status",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let take = harness.hub.take(id).await.expect("take");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/takeover_status",
        &harness.agent_headers(),
        body(&id.to_string(), "a", json!({"waitSeconds": 45})).as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(200)).await;
    harness
        .hub
        .hand_back(id, take.epoch, Some(Private::new("use the blue button")))
        .expect("hand back");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let response = harness
        .tool(
            "takeover_status",
            json!({"id": id.to_string()}),
            agent("a", "A"),
            json!({"waitSeconds": 1}),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(
        response.json()["result"]["notes"],
        json!(["use the blue button"])
    );
}

#[tokio::test]
async fn gone_caller_during_request_human_takeover_keeps_the_note() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let payload = body(&id.to_string(), "a", json!({"reason": "help"}));
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/request_human_takeover",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    wait_until(
        || async {
            let owner = harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|view| view.id == id)
                .map(|view| view.lease.owner);
            (owner == Some(pasokon_core::Owner::AgentRequestedHuman)).then_some(())
        },
        Duration::from_secs(2),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let epoch = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space")
        .lease
        .epoch;
    harness
        .hub
        .hand_back(id, epoch, Some(Private::new("use the blue button")))
        .expect("hand back");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let response = harness
        .tool(
            "takeover_status",
            json!({"id": id.to_string()}),
            agent("a", "A"),
            json!({"waitSeconds": 1}),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(
        response.json()["result"]["notes"],
        json!(["use the blue button"])
    );
}
