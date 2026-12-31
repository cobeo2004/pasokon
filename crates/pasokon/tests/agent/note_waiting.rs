use pasokon_core::{AgentRef, Private};
use serde_json::json;

use super::support::{agent, assert_json};

const NEXT_AGENT: &str = "You have control. Look at the desktop again before you go on.";

fn epoch(harness: &super::support::Harness, id: pasokon_core::SpaceId) -> u64 {
    harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space")
        .lease
        .epoch
}

#[tokio::test]
async fn unasked_note_is_announced_until_takeover_status_reads_it() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let note = "look at the blue button";
    let take = harness.hub.take(id).await.expect("take");
    harness
        .hub
        .hand_back(id, take.epoch, Some(Private::new(note)))
        .expect("hand back");

    let response = harness.tool_id("space_info", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["noteWaiting"], true);
    assert!(!response.text().contains(note), "body: {}", response.text());

    let response = harness.tool_id("screenshot", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["noteWaiting"], true);
    assert!(!response.text().contains(note), "body: {}", response.text());

    let response = harness.tool_id("space_list", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(
        response.json().get("noteWaiting").is_none(),
        "body: {}",
        response.text()
    );

    let response = harness
        .tool_id("takeover_status", id, json!({"waitSeconds": 0}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(
        response.json().get("noteWaiting").is_none(),
        "body: {}",
        response.text()
    );
    assert_json(
        &response,
        200,
        &json!({"result": {
            "state": "agent_in_control",
            "next": NEXT_AGENT,
            "epoch": 3,
            "notes": [note],
        }}),
    );

    let response = harness.tool_id("space_info", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(
        response.json().get("noteWaiting").is_none(),
        "body: {}",
        response.text()
    );
    assert!(!response.text().contains(note), "body: {}", response.text());
}

#[tokio::test]
async fn blank_note_has_no_key() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let take = harness.hub.take(id).await.expect("take");
    harness
        .hub
        .hand_back(id, take.epoch, Some(Private::new("  \n\t ")))
        .expect("hand back");
    let response = harness.tool_id("space_info", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(
        response.json().get("noteWaiting").is_none(),
        "body: {}",
        response.text()
    );
}

#[tokio::test]
async fn note_for_one_agent_has_no_key_for_another() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let note = "note for agent a";
    harness
        .hub
        .request_human(
            id,
            AgentRef {
                id: "agent-a".to_string(),
                label: "Agent A".to_string(),
            },
            Private::new("help"),
            60_000,
        )
        .expect("request human");
    let epoch = epoch(&harness, id);
    harness
        .hub
        .hand_back(id, epoch, Some(Private::new(note)))
        .expect("hand back");

    for (who, label, expected) in [("agent-b", "Agent B", false), ("agent-a", "Agent A", true)] {
        let response = harness
            .tool(
                "space_info",
                json!({"id": id.to_string()}),
                agent(who, label),
                json!({}),
            )
            .await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        let value = response.json();
        assert_eq!(
            value.get("noteWaiting").and_then(|flag| flag.as_bool()),
            expected.then_some(true),
            "body: {}",
            response.text()
        );
        assert!(!response.text().contains(note), "body: {}", response.text());
    }
}
