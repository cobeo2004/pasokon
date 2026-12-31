use std::time::Duration;

use serde_json::json;

use crate::support::agent;
use crate::support::harness::{self, Harness};
use pasokon_core::SpaceId;

async fn type_text(harness: &Harness, id: SpaceId, text: &str) {
    let response = harness
        .tool_id("type_text", id, json!({"text": text}))
        .await;
    assert_eq!(response.status, 200, "type_text: {}", response.text());
}

#[tokio::test]
async fn takeover_in_the_middle_of_a_drag_shows_one_empty_list_then_nothing() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 10.0, "y": 10.0}))
        .await;
    assert_eq!(response.status, 200, "move: {}", response.text());
    let moved = agent::one(&mut stream).await;
    assert_eq!(moved["kind"], "move");
    let before_pointers = harness.front.state.pointers.lock().unwrap().len();
    let gate = harness.front.state.delay_pointer_at(before_pointers + 2);
    let drag = harness.spawn_tool(
        "drag",
        id,
        json!({"fromX": 100.0, "fromY": 100.0, "toX": 500.0, "toY": 500.0}),
    );
    agent::wait_for(|| {
        (harness.front.state.pointers.lock().unwrap().len() >= before_pointers + 2).then_some(())
    })
    .await;
    let first = agent::one(&mut stream).await;
    assert_eq!(first["kind"], "drag");

    let epoch = harness.take(id).await;
    let empty = agent::actions(&mut stream).await;
    assert!(empty.is_empty(), "takeover shows one empty list: {empty:?}");

    gate.notify_one();
    let _ = drag.await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none(),
        "the rest of the drag and cancelled call show nothing"
    );

    let response = harness.hand_back(id, epoch).await;
    assert_eq!(response.status, 200, "hand back: {}", response.text());
    type_text(&harness, id, "after").await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "type");
    assert_eq!(action["x"], json!(null));
    assert_eq!(action["y"], json!(null));
}

#[tokio::test]
async fn takeover_in_the_middle_of_a_long_type_forgets_the_place() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 640.0, "y": 400.0}))
        .await;
    assert_eq!(response.status, 200, "move: {}", response.text());
    let moved = agent::one(&mut stream).await;
    assert_eq!(moved["kind"], "move");
    assert_eq!(moved["x"], json!(0.5));
    assert_eq!(moved["y"], json!(0.5));

    let before_keyboards = harness.front.state.keyboards.lock().unwrap().len();
    let gate = harness.front.state.delay_keyboard_at(before_keyboards + 1);
    let typing = harness.spawn_tool("type_text", id, json!({"text": "a".repeat(120)}));
    agent::wait_for(|| {
        (harness.front.state.keyboards.lock().unwrap().len() > before_keyboards).then_some(())
    })
    .await;
    let first = agent::one(&mut stream).await;
    assert_eq!(first["kind"], "type");
    assert_eq!(first["x"], json!(0.5));
    assert_eq!(first["y"], json!(0.5));

    let epoch = harness.take(id).await;
    let empty = agent::actions(&mut stream).await;
    assert!(empty.is_empty(), "takeover shows one empty list: {empty:?}");

    gate.notify_one();
    let _ = typing.await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none(),
        "the rest of the long text shows nothing while the person has control"
    );

    let response = harness.hand_back(id, epoch).await;
    assert_eq!(response.status, 200, "hand back: {}", response.text());
    type_text(&harness, id, "after hand back").await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "type");
    assert_eq!(action["seq"], 3);
    assert_eq!(action["x"], json!(null));
    assert_eq!(action["y"], json!(null));
}

#[tokio::test]
async fn takeover_while_actions_wait_for_the_screen_size_drops_them() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    let gate = harness.front.state.delay_displays();
    let click = harness
        .tool_id("click", id, json!({"x": 640.0, "y": 400.0}))
        .await;
    assert_eq!(click.status, 200, "click: {}", click.text());
    let moved = harness
        .tool_id("move_mouse", id, json!({"x": 320.0, "y": 200.0}))
        .await;
    assert_eq!(moved.status, 200, "move: {}", moved.text());

    let _epoch = harness.take(id).await;
    let empty = agent::actions(&mut stream).await;
    assert!(
        empty.is_empty(),
        "no action that was waiting may show: {empty:?}"
    );
    gate.notify_one();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none(),
        "waiting actions are discarded"
    );
}
