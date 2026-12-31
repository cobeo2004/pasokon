use std::time::Duration;

use serde_json::json;

use super::input_handback::{init, key_down, lived};
use crate::support::harness;
use crate::support::input_decode::PointerCall;

#[tokio::test]
async fn hand_back_in_the_middle_of_a_batch_sends_nothing_after() {
    let live = lived().await;
    init(&live).await;
    let held_count = live.harness.front.state.keyboards.lock().unwrap().len() + 1;
    live.harness.front.state.hold_keyboard_at(held_count);
    let port = live.harness.port();
    let headers = live.harness.op_headers();
    let viewer_id = live.viewer_id.clone();
    let epoch = live.epoch;
    let task = tokio::spawn(async move {
        let body = json!({
            "epoch": epoch,
            "events": [key_down("a", "KeyA"), key_down("b", "KeyB")],
        })
        .to_string();
        crate::http::request(
            port,
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/input"),
            &headers,
            body.as_bytes(),
        )
        .await
    });
    live.harness
        .front
        .state
        .wait(|state| (state.keyboards.lock().unwrap().len() >= held_count).then_some(()))
        .await;
    let started = std::time::Instant::now();
    let response = live.harness.hand_back(live.id, live.epoch).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "hand back was bounded: {:?}",
        started.elapsed()
    );
    assert_eq!(
        live.harness.front.state.keyboards.lock().unwrap().len(),
        held_count
    );
    assert_eq!(
        live.harness
            .hub
            .snapshot()
            .spaces
            .into_iter()
            .find(|space| space.id == live.id)
            .expect("space")
            .lease
            .owner,
        pasokon_core::Owner::Agent
    );
    task.abort();
}

#[tokio::test]
async fn agent_press_landing_late_is_lifted_on_a_later_input() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let gate = harness.front.state.delay_pointer_at(4);
    let drag = {
        let port = harness.port();
        let headers = harness.agent_headers();
        tokio::spawn(async move {
            let body = json!({
                "space": {"id": id.to_string()},
                "agent": {"id": "agent-a", "label": "Agent A"},
                "args": {"fromX": 0.0, "fromY": 0.0, "toX": 100.0, "toY": 0.0},
            })
            .to_string();
            crate::http::request(
                port,
                "POST",
                "/v1/agent/tools/drag",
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
    let response = harness
        .input(
            &viewer_id,
            epoch,
            json!([{"kind":"move","x":0.5,"y":0.5,"mods":[]}]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let before = harness.front.state.pointers.lock().unwrap().clone();
    assert_eq!(lift_groups(&before), 1, "{before:?}");
    assert!(matches!(before[3], PointerCall::Down { .. }));
    gate.notify_one();
    let mut lifted = false;
    for _ in 0..20 {
        tokio::task::yield_now().await;
        let response = harness
            .input(
                &viewer_id,
                epoch,
                json!([{"kind":"move","x":0.25,"y":0.25,"mods":[]}]),
            )
            .await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        let pointers = harness.front.state.pointers.lock().unwrap().clone();
        if lift_groups(&pointers) >= 2 {
            lifted = true;
            break;
        }
    }
    assert!(lifted, "the late agent press was lifted on a later input");
    drag.abort();
    drop(stream);
}

fn lift_groups(pointers: &[PointerCall]) -> usize {
    pointers
        .windows(4)
        .filter(|window| {
            window[..3]
                .iter()
                .all(|call| matches!(call, PointerCall::Up { .. }))
                && matches!(window[3], PointerCall::Move { .. })
        })
        .count()
}
