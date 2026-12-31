use std::time::Duration;

use serde_json::json;

use super::support::ok_answer;
use crate::support::browser;
use crate::support::calls::{body, drag_going, spawn_tool, started_count};
use crate::support::wait_until;

#[tokio::test]
async fn browser_tools_take_the_input_turn_while_state_reads_alongside() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    browser::answers(
        &harness,
        vec![
            ok_answer(json!({"tabs": [], "page": null})),
            ok_answer(json!({"x": 1.0, "y": 2.0})),
        ],
    );
    let drag = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            "a",
            json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
        ),
    );
    drag_going(&harness, 2).await;
    let state = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "browser_state",
        body(&id.to_string(), "a", json!({})),
    );
    wait_until(
        || async { (started_count(&harness) >= 1).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
    let click = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "browser_click",
        body(&id.to_string(), "a", json!({"selector": "#go"})),
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(started_count(&harness), 1, "click waits for the drag turn");
    let drag_response = drag.await.expect("drag");
    assert_eq!(drag_response.status, 200, "body: {}", drag_response.text());
    let state_response = state.await.expect("state");
    assert_eq!(
        state_response.status,
        200,
        "body: {}",
        state_response.text()
    );
    let click_response = click.await.expect("click");
    crate::support::assert_json(
        &click_response,
        200,
        &json!({"result": {"x": 1.0, "y": 2.0}}),
    );
    assert_eq!(started_count(&harness), 2);
}
