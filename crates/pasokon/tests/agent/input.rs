use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cua_spacesd_client::SpacesdClient;
use cua_spacesd_client::testing::{Fault, FaultProxy};
use pasokon::backend::fake::Op;
use pasokon::daemon::SpaceStatus;
use pasokon_core::{AgentRef, Private};
use serde_json::{Value, json};

use super::http;
use super::support::proxy::ReplyProxy;
use super::support::{Harness, agent, assert_json, error_body, wait_until};

fn body(id: &str, agent_value: Value, args: Value) -> String {
    json!({
        "space": {"id": id},
        "agent": agent_value,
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

fn count_pointer(harness: &Harness, needle: &str) -> usize {
    harness
        .observed_pointer()
        .iter()
        .filter(|item| item.contains(needle))
        .count()
}

fn last_pointer_is_up(harness: &Harness) -> bool {
    harness
        .observed_pointer()
        .last()
        .is_some_and(|item| item.contains("Up("))
}

async fn wait_for_drag_started(harness: &Harness) {
    wait_until(
        || async {
            let pointer = harness.observed_pointer();
            let down = pointer.iter().any(|item| item.contains("Down("));
            let moves = pointer.iter().filter(|item| item.contains("Move(")).count();
            (down && moves >= 2).then_some(())
        },
        Duration::from_secs(2),
    )
    .await;
}

#[tokio::test]
async fn take_during_drag_releases_before_answer_and_nothing_after() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
        ),
    );
    wait_for_drag_started(&harness).await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    assert!(
        last_pointer_is_up(&harness),
        "{:?}",
        harness.observed_pointer()
    );
    let count = harness.observed_pointer().len();
    let response = task.await.expect("drag task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(harness.observed_pointer().len(), count);
}

#[tokio::test]
async fn agent_request_human_during_drag_releases_and_stops() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
        ),
    );
    wait_for_drag_started(&harness).await;
    harness
        .hub
        .request_human(
            id,
            AgentRef {
                id: "agent-b".to_string(),
                label: "Agent B".to_string(),
            },
            Private::new("help"),
            60_000,
        )
        .expect("request human");
    wait_until(
        || async { last_pointer_is_up(&harness).then_some(()) },
        Duration::from_secs(2),
    )
    .await;
    let count = harness.observed_pointer().len();
    let response = task.await.expect("drag task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(harness.observed_pointer().len(), count);
}

#[tokio::test]
async fn pause_during_drag_releases_before_pause_finishes() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
        ),
    );
    wait_for_drag_started(&harness).await;
    let pause = harness.hub.pause(id, false).await.expect("pause starts");
    pause.wait().await.expect("pause finishes");
    assert!(
        last_pointer_is_up(&harness),
        "{:?}",
        harness.observed_pointer()
    );
    let count = harness.observed_pointer().len();
    let response = task.await.expect("drag task");
    assert_json(
        &response,
        409,
        &error_body("space_not_running", "The space is not running."),
    );
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(harness.observed_pointer().len(), count);
}

#[tokio::test]
async fn close_during_drag_releases_before_close_returns() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
        ),
    );
    wait_for_drag_started(&harness).await;
    harness.hub.close(Duration::from_secs(2)).await;
    assert!(
        last_pointer_is_up(&harness),
        "{:?}",
        harness.observed_pointer()
    );
    let count = harness.observed_pointer().len();
    let response = task.await.expect("drag task");
    assert_json(
        &response,
        409,
        &error_body("daemon_not_running", "pasokon is closing."),
    );
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(harness.observed_pointer().len(), count);
}

#[tokio::test]
async fn take_during_long_type_text_stops_text_and_reports_human_in_control() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = FaultProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.set(Fault::Latency(Duration::from_millis(5)));
    let text = "abcdefghij".repeat(1_000);
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "type_text",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"text": text}),
        ),
    );
    wait_until(
        || async {
            harness
                .observed_keyboard()
                .iter()
                .any(|item| item.contains("Type("))
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    let typed_before = harness
        .observed_keyboard()
        .iter()
        .filter(|item| item.contains("Type("))
        .count();
    tokio::time::sleep(Duration::from_millis(60)).await;
    let typed_after = harness
        .observed_keyboard()
        .iter()
        .filter(|item| item.contains("Type("))
        .count();
    assert_eq!(typed_after, typed_before, "no text after take answered");
    let response = task.await.expect("type task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
}

#[tokio::test]
async fn caller_gone_during_drag_releases_and_stops() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let payload = body(
        &id.to_string(),
        agent("agent-a", "Agent A"),
        json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
    );
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/drag",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    wait_for_drag_started(&harness).await;
    drop(stream);
    wait_until(
        || async { last_pointer_is_up(&harness).then_some(()) },
        Duration::from_secs(2),
    )
    .await;
    assert!(
        count_pointer(&harness, "Move(") < 40,
        "the drag must stop at the caller going away: {:?}",
        harness.observed_pointer()
    );
    let count = harness.observed_pointer().len();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(harness.observed_pointer().len(), count);
}

#[tokio::test]
async fn take_during_slow_click_does_not_drop_the_step() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = FaultProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.set(Fault::Latency(Duration::from_millis(80)));
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "click",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"x": 10.0, "y": 20.0, "button": "left", "count": 1}),
        ),
    );
    wait_until(
        || async {
            harness
                .observed_pointer()
                .iter()
                .any(|item| item.contains("Click("))
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    let pointer = harness.observed_pointer();
    let click = pointer
        .iter()
        .position(|item| item.contains("Click("))
        .expect("click arrived");
    assert!(
        !pointer[click + 1..].iter().any(|item| item.contains("Up(")),
        "a finished click needs no extra release: {pointer:?}"
    );
    let response = task.await.expect("click task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
}

#[tokio::test]
async fn step_failing_after_down_still_releases() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .mock
        .state
        .pointer_not_moved
        .store(true, Ordering::SeqCst);
    let response = harness
        .tool_id(
            "drag",
            id,
            json!({"fromX": 10, "fromY": 10, "toX": 50, "toY": 10}),
        )
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    let pointer = harness.observed_pointer();
    let down = pointer
        .iter()
        .position(|item| item.contains("Down("))
        .expect("down arrived");
    let after = &pointer[down + 1..];
    assert!(after.iter().any(|item| item.contains("Up(")), "{pointer:?}");
    assert!(
        !after.iter().any(|item| item.contains("Move(")),
        "{pointer:?}"
    );
}

#[tokio::test]
async fn take_answers_within_500ms_when_release_cannot_finish() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = FaultProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
        ),
    );
    wait_for_drag_started(&harness).await;
    proxy.set(Fault::Latency(Duration::from_millis(1_500)));
    let started = Instant::now();
    let outcome = tokio::time::timeout(Duration::from_millis(600), harness.hub.take(id))
        .await
        .expect("take stays bounded by its release limit")
        .expect("take succeeds");
    assert!(
        started.elapsed() < Duration::from_millis(600),
        "take took {:?}",
        started.elapsed()
    );
    assert!(outcome.epoch > 1);
    proxy.set(Fault::Pass);
    let response = tokio::time::timeout(Duration::from_millis(250), task)
        .await
        .expect("drag also ends once take is answered")
        .expect("drag task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
}

#[tokio::test]
async fn first_input_resets_once_and_power_change_reconnects() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let connects = |harness: &Harness| {
        harness
            .fake
            .calls()
            .iter()
            .filter(|(op, space)| *op == Op::Connect && *space == Some(id))
            .count()
    };
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 1.0, "y": 2.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    let pointer = harness.observed_pointer();
    assert_eq!(pointer.len(), 4, "{pointer:?}");
    assert!(pointer[..3].iter().all(|item| item.contains("Up(")));
    assert!(pointer[3].contains("Move("));
    let keyboard = harness.observed_keyboard();
    assert_eq!(keyboard.len(), 4, "{keyboard:?}");
    assert!(keyboard.iter().all(|item| item.contains("Up(")));
    assert_eq!(connects(&harness), 1);

    let response = harness
        .tool_id("move_mouse", id, json!({"x": 3.0, "y": 4.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(harness.observed_pointer().len(), 5);
    assert_eq!(harness.observed_keyboard().len(), 4);
    assert_eq!(connects(&harness), 1);

    harness
        .hub
        .pause(id, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    harness
        .hub
        .start(id)
        .await
        .expect("start starts")
        .wait()
        .await
        .expect("start finishes");
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 5.0, "y": 6.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(connects(&harness), 2);
    assert_eq!(harness.observed_pointer().len(), 9);
    assert_eq!(harness.observed_keyboard().len(), 8);
}

#[tokio::test]
async fn transport_error_drops_connection_and_failed_change_is_sent_once() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    let connects = || {
        harness
            .fake
            .calls()
            .iter()
            .filter(|(op, space)| *op == Op::Connect && *space == Some(id))
            .count()
    };
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 1.0, "y": 1.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(count_pointer(&harness, "Move("), 1);
    assert_eq!(connects(), 1);

    proxy.drop_next_reply();
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 2.0, "y": 2.0}))
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    assert_eq!(count_pointer(&harness, "Move("), 2);
    assert_eq!(connects(), 1);

    let response = harness
        .tool_id("move_mouse", id, json!({"x": 3.0, "y": 3.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(count_pointer(&harness, "Move("), 3);
    assert_eq!(connects(), 2);
}

#[tokio::test]
async fn second_agent_change_is_busy_while_read_works() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"fromX": 0, "fromY": 0, "toX": 1000, "toY": 0}),
        ),
    );
    wait_for_drag_started(&harness).await;
    let response = harness
        .tool(
            "move_mouse",
            json!({"id": id.to_string()}),
            agent("agent-b", "Agent B"),
            json!({"x": 9.0, "y": 9.0}),
        )
        .await;
    assert_json(
        &response,
        409,
        &error_body("space_busy", "Another agent is changing the space."),
    );
    let response = harness
        .tool(
            "list_windows",
            json!({"id": id.to_string()}),
            agent("agent-b", "Agent B"),
            json!({}),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let response = task.await.expect("drag task");
    assert_eq!(response.status, 200, "body: {}", response.text());
}

#[tokio::test]
async fn call_on_paused_desktop_starts_it() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .hub
        .pause(id, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    let response = harness.tool_id("get_screen_size", id, json!({})).await;
    assert_json(
        &response,
        200,
        &json!({"result": {"width": 1280.0, "height": 800.0}}),
    );
    let view = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space");
    assert_eq!(view.status, SpaceStatus::Running);
    assert!(
        harness
            .fake
            .calls()
            .iter()
            .any(|(op, space)| *op == Op::Start && *space == Some(id))
    );
}
