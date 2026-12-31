use std::time::Duration;

use serde_json::json;

use crate::support::harness;
use crate::support::input_decode::PointerCall;

#[tokio::test]
async fn person_input_does_not_wait_for_a_stuck_agent_turn() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    harness.front.state.hold_pointer_at(4);
    let click = {
        let port = harness.port();
        let headers = harness.agent_headers();
        tokio::spawn(async move {
            let body = json!({
                "space": {"id": id.to_string()},
                "agent": {"id": "agent-a", "label": "Agent A"},
                "args": {"x": 1.0, "y": 1.0},
            })
            .to_string();
            crate::http::request(
                port,
                "POST",
                "/v1/agent/tools/click",
                &headers,
                body.as_bytes(),
            )
            .await
        })
    };
    harness
        .front
        .state
        .wait(|state| (state.pointers.lock().unwrap().len() >= 4).then_some(()))
        .await;
    let epoch = harness.take(id).await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let viewer_id = stream
        .record()
        .await
        .expect("opened")
        .viewer_id()
        .to_string();
    harness.front.media.wait_connections(1).await;
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        harness.input(
            &viewer_id,
            epoch,
            json!([{"kind":"move","x":0.5,"y":0.5,"mods":[]}]),
        ),
    )
    .await
    .expect("person input is not blocked by the agent turn");
    assert_eq!(response.status, 200, "body: {}", response.text());
    let pointers = harness.front.state.pointers.lock().unwrap().clone();
    assert!(
        pointers
            .iter()
            .any(|call| matches!(call, PointerCall::Move { x: Some(640.0), .. })),
        "{pointers:?}"
    );
    click.abort();
    drop(stream);
}
