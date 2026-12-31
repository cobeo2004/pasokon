use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use serde_json::json;

use super::support::calls::{body, connects, drag_going, spawn_tool};
use super::support::proxy::ReplyProxy;
use super::support::{agent, assert_json, error_body, wait_until};

#[tokio::test]
async fn parallel_input_of_one_agent_waits_for_the_drag() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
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
    wait_until(
        || async {
            let pointer = harness.observed_pointer();
            let down = pointer.iter().any(|item| item.contains("Down("));
            let moves = pointer.iter().filter(|item| item.contains("Move(")).count();
            (down && moves >= 3).then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let second = harness
        .tool(
            "move_mouse",
            json!({"id": id.to_string()}),
            agent("a", "A"),
            json!({"x": 5, "y": 5}),
        )
        .await;
    assert_eq!(second.status, 200, "body: {}", second.text());
    let drag_response = drag.await.expect("drag task");
    assert_eq!(drag_response.status, 200, "body: {}", drag_response.text());

    let pointer = harness.observed_pointer();
    assert_eq!(pointer.len(), 46, "{pointer:?}");
    assert!(pointer[..3].iter().all(|item| item.contains("Up(")));
    assert!(pointer[3].contains("Down("));
    assert!(pointer[4..44].iter().all(|item| item.contains("Move(")));
    assert!(pointer[44].contains("Up("));
    assert!(
        pointer[45].contains("Move("),
        "the other move waits: {pointer:?}"
    );
    assert!(pointer[45].contains("x: 5.0"), "{pointer:?}");
    assert!(
        !pointer[4..44].iter().any(|item| item.contains("Up(")),
        "no reset during the drag: {pointer:?}"
    );
    let keyboard = harness.observed_keyboard();
    assert_eq!(keyboard.len(), 4, "{keyboard:?}");
    assert!(keyboard.iter().all(|item| item.contains("Up(")));
}

#[tokio::test]
async fn press_key_and_drag_take_cut_off_keeps_the_reset_mark() {
    let harness = super::support::start().await;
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
    let typing = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "press_key",
        body(&id.to_string(), "a", json!({"key": "a", "repeat": 50})),
    );
    wait_until(
        || async {
            (harness
                .observed_keyboard()
                .iter()
                .filter(|item| item.contains("Press("))
                .count()
                >= 5)
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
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
    let typing_response = typing.await.expect("typing task");
    assert_eq!(
        typing_response.status,
        200,
        "body: {}",
        typing_response.text()
    );
    drag_going(&harness, 2).await;
    proxy.hold_replies(true);
    tokio::time::sleep(Duration::from_millis(40)).await;
    let take = harness.hub.take(id).await.expect("take");
    proxy.hold_replies(false);
    let drag_response = tokio::time::timeout(Duration::from_secs(2), drag)
        .await
        .expect("drag ends after take")
        .expect("drag task");
    assert_json(
        &drag_response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    tokio::time::sleep(Duration::from_millis(150)).await;
    harness
        .hub
        .hand_back(id, take.epoch, None)
        .expect("hand back");
    let pointer_before = harness.observed_pointer().len();
    let keys_before = harness.observed_keyboard().len();
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 9, "y": 9}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(connects(&harness, id), 1, "same connection");
    let pointer = harness.observed_pointer();
    let fresh = &pointer[pointer_before..];
    assert_eq!(fresh.len(), 4, "three reset ups and the move: {fresh:?}");
    assert!(fresh[..3].iter().all(|item| item.contains("Up(")));
    assert!(fresh[3].contains("Move("));
    let keyboard = harness.observed_keyboard();
    assert_eq!(keyboard.len() - keys_before, 4, "{keyboard:?}");
    assert!(
        keyboard[keys_before..]
            .iter()
            .all(|item| item.contains("Up("))
    );
}

#[tokio::test]
async fn waiting_input_cancelled_by_take_sends_nothing() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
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
    let second = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "move_mouse",
        body(&id.to_string(), "a", json!({"x": 99, "y": 99})),
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    let drag_response = drag.await.expect("drag task");
    let second_response = second.await.expect("second task");
    assert_json(
        &drag_response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    assert_json(
        &second_response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !harness
            .observed_pointer()
            .iter()
            .any(|item| item.contains("x: 99.0")),
        "the waiting call sent nothing: {:?}",
        harness.observed_pointer()
    );
}
