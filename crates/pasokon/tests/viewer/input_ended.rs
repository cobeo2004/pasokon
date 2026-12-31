use std::time::Duration;

use serde_json::json;

use crate::support::input_decode::{KeyCall, KeyboardCall};

use super::input_handback::{Live, init, key_down, lived};

/// Closes the picture while the first event of a batch is on its way.
async fn end_during_batch(live: Live, wait: Duration) -> Vec<KeyboardCall> {
    init(&live).await;
    let state = std::sync::Arc::clone(&live.harness.front.state);
    let at = state.pointers.lock().unwrap().len() + 1;
    let gate = state.delay_pointer_at(at);
    let before = state.keyboards.lock().unwrap().len();
    let headers = live.harness.op_headers();
    let port = live.harness.port();
    let target = format!("/v1/operator/viewers/{}/input", live.viewer_id);
    let body = json!({"epoch": live.epoch, "events": [
        {"kind":"button","button":"left","down":true,"x":0.5,"y":0.5,"mods":[]},
        key_down("b", "KeyB"),
    ]})
    .to_string();
    let batch = tokio::spawn(async move {
        crate::http::request(port, "POST", &target, &headers, body.as_bytes()).await
    });
    state
        .wait(|state| (state.pointers.lock().unwrap().len() >= at).then_some(()))
        .await;
    drop(live.stream);
    state
        .wait(|state| (state.close_count() > 0).then_some(()))
        .await;
    tokio::time::sleep(wait).await;
    gate.notify_one();
    let response = batch.await.expect("batch");
    assert_eq!(response.status, 404, "body: {}", response.text());
    assert_eq!(response.json()["error"]["code"], "viewer_gone");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let ups = state.pointers.lock().unwrap()[at..].to_vec();
    assert!(!ups.is_empty(), "the button stayed down");
    state.keyboards.lock().unwrap()[before..].to_vec()
}

fn b_down() -> KeyboardCall {
    KeyboardCall::Down {
        key: Some(KeyCall::Character("b".to_string())),
    }
}

#[tokio::test]
async fn a_batch_presses_nothing_after_its_viewer_ended() {
    let calls = end_during_batch(lived().await, Duration::from_millis(100)).await;
    assert!(!calls.contains(&b_down()), "{calls:?}");
}

#[tokio::test]
async fn a_press_that_outlasts_the_viewer_release_is_lifted() {
    let calls = end_during_batch(lived().await, Duration::from_millis(1300)).await;
    assert!(!calls.contains(&b_down()), "{calls:?}");
}

#[tokio::test]
async fn nothing_is_pressed_after_a_hand_back_that_did_not_wait() {
    let live = lived().await;
    let state = std::sync::Arc::clone(&live.harness.front.state);
    let gate = state.delay_pointer_at(1);
    let events = json!([key_down("a", "KeyA")]);
    let input = live.harness.input(&live.viewer_id, live.epoch, events);
    let back = async {
        state
            .wait(|state| (!state.pointers.lock().unwrap().is_empty()).then_some(()))
            .await;
        let response = live.harness.hand_back(live.id, live.epoch).await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        gate.notify_one();
    };
    let (response, ()) = tokio::join!(input, back);
    assert_eq!(response.status, 409, "body: {}", response.text());
    let calls = state.keyboards.lock().unwrap().clone();
    let a = KeyCall::Character("a".to_string());
    assert!(
        !calls.contains(&KeyboardCall::Down { key: Some(a) }),
        "{calls:?}"
    );
}
