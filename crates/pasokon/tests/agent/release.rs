use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;

use super::support::calls::{body, connects, spawn_tool};
use super::support::proxy::ReplyProxy;
use super::support::{assert_json, error_body, wait_until};

#[tokio::test]
async fn failed_up_keeps_the_reset_mark() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .mock
        .state
        .pointer_not_moved
        .store(true, Ordering::SeqCst);
    harness.server.fail_next_release();
    let response = harness.tool_id("click", id, json!({"x": 1, "y": 2})).await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    assert_eq!(connects(&harness, id), 1);
    harness
        .mock
        .state
        .pointer_not_moved
        .store(false, Ordering::SeqCst);
    let pointer_before = harness.observed_pointer().len();
    let keys_before = harness.observed_keyboard().len();
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 5, "y": 6}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(
        connects(&harness, id),
        1,
        "the mark stays on this connection"
    );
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
async fn failed_chord_releases_its_keys_in_reverse_order() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 1, "y": 1}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    harness
        .mock
        .state
        .pointer_not_moved
        .store(true, Ordering::SeqCst);
    let keys_before = harness.observed_keyboard().len();
    let response = harness
        .tool_id(
            "click",
            id,
            json!({"x": 3, "y": 3, "modifiers": ["ctrl", "shift"]}),
        )
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    let keyboard = harness.observed_keyboard();
    let ups = &keyboard[keys_before..];
    assert_eq!(ups.len(), 2, "both chord keys are released: {keyboard:?}");
    assert!(
        ups[0].contains("Up(") && ups[0].contains("Named(Shift)"),
        "{ups:?}"
    );
    assert!(
        ups[1].contains("Up(") && ups[1].contains("Named(Control)"),
        "{ups:?}"
    );
    assert!(
        harness
            .observed_pointer()
            .last()
            .is_some_and(|item| item.contains("Up(")),
        "the button is released too: {:?}",
        harness.observed_pointer()
    );
}

#[tokio::test]
async fn take_during_reset_before_key_ups_sends_no_key_up() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = cua_spacesd_client::SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    // Hold the reply to the third reset pointer Up (the right button).
    proxy.hold_after_request(&[0x2a, 0x02, 0x10, 0x02]);
    let drag = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            "a",
            json!({"fromX": 0, "fromY": 0, "toX": 100, "toY": 0}),
        ),
    );
    wait_until(
        || async {
            let pointer = harness.observed_pointer();
            (pointer.iter().filter(|item| item.contains("Up(")).count() == 3).then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    assert_eq!(harness.observed_keyboard().len(), 0);
    proxy.hold_replies(false);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(
        harness.observed_keyboard().len(),
        0,
        "no key Up after the turn was cancelled"
    );
    let response = drag.await.expect("drag task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
}
