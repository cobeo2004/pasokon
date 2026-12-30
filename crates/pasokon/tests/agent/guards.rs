use std::sync::atomic::Ordering;
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon::backend::fake::Op;
use pasokon_core::{AgentRef, Private, SpaceId};
use serde_json::{Value, json};

use super::http;
use super::support::proxy::ReplyProxy;
use super::support::{Harness, agent, assert_json, error_body, wait_until};

fn body(id: &str, who: &str, args: Value) -> String {
    json!({
        "space": {"id": id},
        "agent": agent(who, "Agent"),
        "args": args
    })
    .to_string()
}

fn spawn_tool(
    port: u16,
    headers: Vec<(String, String)>,
    name: &str,
    body: String,
) -> tokio::task::JoinHandle<http::Response> {
    let target = format!("/v1/agent/tools/{name}");
    tokio::spawn(
        async move { http::request(port, "POST", &target, &headers, body.as_bytes()).await },
    )
}

fn connects(harness: &Harness, id: SpaceId) -> usize {
    harness
        .fake
        .calls()
        .iter()
        .filter(|(op, space)| *op == Op::Connect && *space == Some(id))
        .count()
}

async fn drag_going(harness: &Harness, moves: usize) {
    wait_until(
        || async {
            let pointer = harness.observed_pointer();
            let down = pointer.iter().any(|item| item.contains("Down("));
            let count = pointer.iter().filter(|item| item.contains("Move(")).count();
            (down && count >= moves).then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
}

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
async fn waiting_input_after_timeout_uses_the_new_connection() {
    let harness = super::support::start_with_timeouts(
        Duration::from_millis(300),
        Duration::from_millis(500),
        Duration::from_millis(200),
    )
    .await;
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
    assert_eq!(connects(&harness, id), 1);
    let before = harness.observed_pointer().len();
    proxy.hold_replies(true);
    let one = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "move_mouse",
        body(&id.to_string(), "a", json!({"x": 5, "y": 5})),
    );
    wait_until(
        || async { (harness.observed_pointer().len() > before).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
    let two = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "move_mouse",
        body(&id.to_string(), "a", json!({"x": 6, "y": 6})),
    );
    let one_response = one.await.expect("first task");
    assert_json(
        &one_response,
        500,
        &error_body("backend_failed", "The desktop did not answer in time."),
    );
    proxy.hold_replies(false);
    let two_response = tokio::time::timeout(Duration::from_secs(2), two)
        .await
        .expect("second ends")
        .expect("second task");
    assert_eq!(two_response.status, 200, "body: {}", two_response.text());
    assert_eq!(connects(&harness, id), 2);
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

#[tokio::test]
async fn gone_caller_during_takeover_status_keeps_the_note() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .hub
        .request_human(
            id,
            AgentRef {
                id: "a".to_string(),
                label: "A".to_string(),
            },
            Private::new("help"),
            600_000,
        )
        .expect("request human");
    let payload = body(&id.to_string(), "a", json!({"waitSeconds": 45}));
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/takeover_status",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let take = harness.hub.take(id).await.expect("take");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/takeover_status",
        &harness.agent_headers(),
        body(&id.to_string(), "a", json!({"waitSeconds": 45})).as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(200)).await;
    harness
        .hub
        .hand_back(id, take.epoch, Some(Private::new("use the blue button")))
        .expect("hand back");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let response = harness
        .tool(
            "takeover_status",
            json!({"id": id.to_string()}),
            agent("a", "A"),
            json!({"waitSeconds": 1}),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(
        response.json()["result"]["notes"],
        json!(["use the blue button"])
    );
}

#[tokio::test]
async fn gone_caller_during_request_human_takeover_keeps_the_note() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let payload = body(&id.to_string(), "a", json!({"reason": "help"}));
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/request_human_takeover",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    wait_until(
        || async {
            let owner = harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|view| view.id == id)
                .map(|view| view.lease.owner);
            (owner == Some(pasokon_core::Owner::AgentRequestedHuman)).then_some(())
        },
        Duration::from_secs(2),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let epoch = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space")
        .lease
        .epoch;
    harness
        .hub
        .hand_back(id, epoch, Some(Private::new("use the blue button")))
        .expect("hand back");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let response = harness
        .tool(
            "takeover_status",
            json!({"id": id.to_string()}),
            agent("a", "A"),
            json!({"waitSeconds": 1}),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(
        response.json()["result"]["notes"],
        json!(["use the blue button"])
    );
}

#[tokio::test]
async fn late_failure_on_old_connection_keeps_new_cache_entry() {
    let harness = super::support::start_with_timeouts(
        Duration::from_millis(800),
        Duration::from_millis(800),
        Duration::from_millis(200),
    )
    .await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    let response = harness.tool_id("list_windows", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(connects(&harness, id), 1);
    proxy.hold_replies(true);
    let one = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "list_windows",
        body(&id.to_string(), "a", json!({})),
    );
    tokio::time::sleep(Duration::from_millis(400)).await;
    let two = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "list_windows",
        body(&id.to_string(), "a", json!({})),
    );
    let one_response = one.await.expect("first task");
    assert_json(
        &one_response,
        500,
        &error_body("backend_failed", "The desktop did not answer in time."),
    );
    harness.fake.set_client(id, harness.client.clone());
    let response = harness.tool_id("list_windows", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let cached_connects = connects(&harness, id);
    let two_response = two.await.expect("second task");
    assert_json(
        &two_response,
        500,
        &error_body("backend_failed", "The desktop did not answer in time."),
    );
    let response = harness.tool_id("list_windows", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(
        connects(&harness, id),
        cached_connects,
        "the new connection stays cached"
    );
}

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
