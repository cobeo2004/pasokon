use cua_spacesd_client::pb;
use serde_json::json;

use crate::support::harness;
use crate::support::input_decode::{KeyCall, KeyboardCall};

use super::input_handback::{init, key_down, lived};

fn f13() -> KeyCall {
    KeyCall::Named(pb::Key::F13 as i32)
}

fn a_up() -> KeyboardCall {
    KeyboardCall::Up {
        key: Some(KeyCall::Character("a".to_string())),
    }
}

#[tokio::test]
async fn a_key_the_desktop_lacks_does_not_block_the_agent() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    harness.front.state.refuse_key(f13());
    let response = harness
        .tool_id("press_key", id, json!({"key": "f13"}))
        .await;
    assert_eq!(response.status, 500, "body: {}", response.text());
    for _ in 0..2 {
        let response = harness
            .tool_id("move_mouse", id, json!({"x": 1.0, "y": 1.0}))
            .await;
        assert_eq!(response.status, 200, "body: {}", response.text());
    }
    let epoch = harness.take(id).await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let viewer_id = stream
        .record()
        .await
        .expect("opened")
        .viewer_id()
        .to_string();
    let events = json!([{"kind":"move","x":0.5,"y":0.5,"mods":[]}]);
    let response = harness.input(&viewer_id, epoch, events).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
}

#[tokio::test]
async fn a_key_the_desktop_lacks_does_not_block_a_person_or_the_next_agent() {
    let live = lived().await;
    init(&live).await;
    let state = &live.harness.front.state;
    state.refuse_key(f13());
    let events = json!([key_down("a", "KeyA")]);
    let response = live
        .harness
        .input(&live.viewer_id, live.epoch, events)
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let events = json!([key_down("F13", "F13")]);
    let response = live
        .harness
        .input(&live.viewer_id, live.epoch, events)
        .await;
    assert_eq!(response.status, 500, "body: {}", response.text());
    let response = live.harness.hand_back(live.id, live.epoch).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(
        state.keyboards.lock().unwrap().contains(&a_up()),
        "a stayed down"
    );
    let args = json!({"x": 1.0, "y": 1.0});
    let response = live.harness.tool_id("move_mouse", live.id, args).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let epoch = live.harness.take(live.id).await;
    let events = json!([key_down("b", "KeyB")]);
    let response = live.harness.input(&live.viewer_id, epoch, events).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
}
