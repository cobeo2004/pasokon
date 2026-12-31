use std::time::Duration;

use pasokon::daemon::TakeoverState;
use pasokon_core::{Owner, Private};
use serde_json::json;

use super::http;
use super::results::check_result;
use super::support::{agent, assert_json, error_body, wait_until};

const NEXT_WAITING: &str = "A person has been asked. Call takeover_status again to keep waiting.";
const NEXT_HUMAN: &str =
    "A person is in control. Call takeover_status again to wait until they hand back.";
const NEXT_AGENT: &str = "You have control. Look at the desktop again before you go on.";

#[tokio::test]
async fn takeover_states_notes_and_timeout_are_exact() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let id_text = id.to_string();
    let a = agent("agent-a", "Agent A");
    let b = agent("agent-b", "Agent B");

    let response = harness
        .tool(
            "takeover_status",
            json!({"id": id_text}),
            a.clone(),
            json!({"waitSeconds": 0}),
        )
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"state": "agent_in_control", "next": NEXT_AGENT, "epoch": 1, "notes": []}}),
    );
    check_result("takeover_status", &response.json()["result"]);

    let port = harness.port();
    let headers = harness.agent_headers();
    let body = json!({
        "space": {"id": id_text},
        "agent": a,
        "args": {"reason": "please sign in"}
    })
    .to_string();
    let request_task = tokio::spawn(async move {
        http::request(
            port,
            "POST",
            "/v1/agent/tools/request_human_takeover",
            &headers,
            body.as_bytes(),
        )
        .await
    });
    wait_until(
        || async {
            let view = harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|view| view.id == id)?;
            (view.lease.owner == Owner::AgentRequestedHuman).then_some(())
        },
        Duration::from_secs(2),
    )
    .await;

    let response = harness
        .tool_id("takeover_status", id, json!({"waitSeconds": 0}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "state": "waiting",
            "next": NEXT_WAITING,
            "epoch": 2,
            "expiresAt": 1_900_000,
        }}),
    );
    let response = harness.tool_id("space_info", id, json!({})).await;
    assert_eq!(
        response.json()["result"]["control"],
        "agent_requested_human"
    );

    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    let epoch = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space")
        .lease
        .epoch;
    let response = request_task.await.expect("request task");
    assert_json(
        &response,
        200,
        &json!({"result": {"state": "human_in_control", "next": NEXT_HUMAN, "epoch": 3}}),
    );
    let response = harness
        .tool_id("takeover_status", id, json!({"waitSeconds": 0}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"state": "human_in_control", "next": NEXT_HUMAN, "epoch": 3}}),
    );
    let response = harness.tool_id("space_info", id, json!({})).await;
    check_result("space_info", &response.json()["result"]);
    assert_eq!(response.json()["result"]["control"], "human");

    let hand_back = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            &json!({"epoch": epoch, "note": "note for A"}).to_string(),
        )
        .await;
    assert_eq!(hand_back.status, 200, "body: {}", hand_back.text());

    let response = harness
        .tool(
            "takeover_status",
            json!({"id": id_text}),
            b,
            json!({"waitSeconds": 0}),
        )
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"state": "agent_in_control", "next": NEXT_AGENT, "epoch": 4, "notes": []}}),
    );
    let response = harness
        .tool_id("takeover_status", id, json!({"waitSeconds": 0}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "state": "agent_in_control",
            "next": NEXT_AGENT,
            "epoch": 4,
            "notes": ["note for A"],
        }}),
    );
    let response = harness
        .tool_id("takeover_status", id, json!({"waitSeconds": 0}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"state": "agent_in_control", "next": NEXT_AGENT, "epoch": 4, "notes": []}}),
    );
    let response = harness
        .tool_id("takeover_status", id, json!({"waitSeconds": 45}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"state": "agent_in_control", "next": NEXT_AGENT, "epoch": 4, "notes": []}}),
    );

    harness
        .hub
        .request_human(
            id,
            pasokon_core::AgentRef {
                id: "agent-a".to_string(),
                label: "Agent A".to_string(),
            },
            Private::new("again"),
            1_000,
        )
        .expect("request human");
    harness.clock.advance(1_001);
    let response = harness
        .tool_id("takeover_status", id, json!({"waitSeconds": 0}))
        .await;
    assert_json(
        &response,
        409,
        &error_body(
            "takeover_timeout",
            "Nobody answered in time. Do not ask again. Try your work again later.",
        ),
    );
}

#[tokio::test]
async fn hub_takeover_timeout_maps_to_the_same_error() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .hub
        .request_human(
            id,
            pasokon_core::AgentRef {
                id: "agent-a".to_string(),
                label: "Agent A".to_string(),
            },
            Private::new("again"),
            1_000,
        )
        .expect("request human");
    harness.clock.advance(1_001);
    let state = harness.hub.takeover_status(id, "agent-a", 0).await.unwrap();
    assert_eq!(
        state.state,
        TakeoverState::HumanInControl { timed_out: true }
    );
    assert_eq!(state.epoch, 3);
}
