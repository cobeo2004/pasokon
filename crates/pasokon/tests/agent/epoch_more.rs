use std::time::Instant;

use serde_json::json;

use super::results::check_result;
use super::support::epoch::{HUMAN, INVALID, call_tool, space_epoch};
use super::support::{assert_json, error_body};

#[tokio::test]
async fn space_info_epoch_and_the_epoch_after_hand_back_work() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let epoch = space_epoch(&harness, id).await;
    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(epoch)),
        json!({"x": 1, "y": 2}),
    )
    .await;
    assert_json(&response, 200, &json!({"result": {}}));

    let taken = harness.hub.take(id).await.expect("take");
    let response = call_tool(
        &harness,
        "takeover_status",
        id,
        None,
        json!({"waitSeconds": 0}),
    )
    .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = response.json()["result"].clone();
    check_result("takeover_status", &result);
    assert_eq!(result["state"], "human_in_control");
    assert_eq!(result["epoch"], taken.epoch);

    harness
        .hub
        .hand_back(id, taken.epoch, None)
        .expect("hand back");
    let response = call_tool(
        &harness,
        "takeover_status",
        id,
        None,
        json!({"waitSeconds": 0}),
    )
    .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = response.json()["result"].clone();
    check_result("takeover_status", &result);
    assert_eq!(result["state"], "agent_in_control");
    let new_epoch = result["epoch"].as_u64().expect("epoch");
    assert_eq!(new_epoch, epoch + 2);

    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(new_epoch)),
        json!({"x": 3, "y": 4}),
    )
    .await;
    assert_json(&response, 200, &json!({"result": {}}));
    let started = Instant::now();
    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(epoch)),
        json!({"x": 5, "y": 6}),
    )
    .await;
    assert_json(&response, 409, &error_body("human_in_control", HUMAN));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "stale epoch refusal took {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn epoch_must_be_a_non_negative_integer() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    for epoch in [json!(-1), json!("1"), json!(1.5), json!(true)] {
        let response = call_tool(
            &harness,
            "click",
            id,
            Some(epoch.clone()),
            json!({"x": 1, "y": 2}),
        )
        .await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }
    assert!(harness.observed_pointer().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daemon_side_tools_accept_and_ignore_epoch() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    for (name, args) in [
        ("space_list", json!({})),
        ("space_info", json!({})),
        ("takeover_status", json!({"waitSeconds": 0})),
    ] {
        let response = call_tool(&harness, name, id, Some(json!(99)), args).await;
        assert_eq!(response.status, 200, "{name}: {}", response.text());
    }

    let body = json!({
        "space": {"id": id.to_string()},
        "agent": super::support::agent("agent-a", "Agent A"),
        "args": {"reason": "help", "timeoutSeconds": 5},
        "epoch": 99
    })
    .to_string();
    let port = harness.port();
    let headers = harness.agent_headers();
    let request = tokio::spawn(async move {
        super::http::request(
            port,
            "POST",
            "/v1/agent/tools/request_human_takeover",
            &headers,
            body.as_bytes(),
        )
        .await
    });
    super::support::wait_until(
        || async {
            harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == id)
                .filter(|space| space.lease.owner == pasokon_core::Owner::AgentRequestedHuman)
                .map(|_| ())
        },
        std::time::Duration::from_secs(2),
    )
    .await;
    harness.hub.take(id).await.expect("take");
    let response = request.await.expect("join");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["result"]["state"], "human_in_control");
}
