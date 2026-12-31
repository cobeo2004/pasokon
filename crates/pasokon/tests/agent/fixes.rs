use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cua_spacesd_client::SpacesdClient;
use pasokon::backend::fake::Op;
use pasokon_core::{AgentRef, Private, SpaceId};
use serde_json::{Value, json};

use super::http;
use super::support::proxy::ReplyProxy;
use super::support::{Harness, agent, assert_json, error_body, wait_until};

const TIMEOUT_ERROR: &str = "The desktop did not answer in time.";
const POINTER_UP_LEFT: &[u8] = &[0x2a, 0x02, 0x10, 0x01];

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

fn connects(harness: &Harness, id: SpaceId) -> usize {
    harness
        .fake
        .calls()
        .iter()
        .filter(|(op, space)| *op == Op::Connect && *space == Some(id))
        .count()
}

fn grpc_requests(harness: &Harness) -> u64 {
    harness
        .mock
        .state
        .observed
        .grpc_requests
        .load(Ordering::Relaxed)
}

fn observed_windows(harness: &Harness) -> Vec<String> {
    harness
        .mock
        .state
        .observed
        .windows
        .lock()
        .expect("windows lock")
        .clone()
}

async fn frozen_harness(
    request: Duration,
    launch: Duration,
    release: Duration,
) -> (Harness, ReplyProxy, SpaceId) {
    let harness = super::support::start_with_timeouts(request, launch, release).await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    (harness, proxy, id)
}

#[tokio::test]
async fn release_cut_off_marks_connection_for_reset() {
    let harness = super::support::start_with_timeouts(
        Duration::from_secs(2),
        Duration::from_secs(2),
        Duration::from_millis(80),
    )
    .await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 1.0, "y": 1.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    let before_prewarm = harness.observed_pointer().len();
    proxy.hold_after_request(POINTER_UP_LEFT);
    harness
        .mock
        .state
        .pointer_not_moved
        .store(true, Ordering::SeqCst);
    let started = Instant::now();
    let response = harness
        .tool_id(
            "drag",
            id,
            json!({"fromX": 10, "fromY": 10, "toX": 50, "toY": 10}),
        )
        .await;
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "the release limit cut it short: {:?}",
        started.elapsed()
    );
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    assert!(
        harness.observed_pointer()[before_prewarm..]
            .iter()
            .any(|item| item.contains("Up("))
    );
    assert_eq!(connects(&harness, id), 1);
    harness
        .mock
        .state
        .pointer_not_moved
        .store(false, Ordering::SeqCst);
    proxy.hold_replies(false);

    let before_pointer = harness.observed_pointer().len();
    let before_keys = harness.observed_keyboard().len();
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 2.0, "y": 2.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(connects(&harness, id), 1, "the same connection is reused");
    let pointer = harness.observed_pointer();
    let fresh = &pointer[before_pointer..];
    assert_eq!(fresh.len(), 4, "three reset ups and the move: {fresh:?}");
    assert!(fresh[..3].iter().all(|item| item.contains("Up(")));
    assert!(fresh[3].contains("Move("));
    let keyboard = harness.observed_keyboard();
    assert_eq!(keyboard.len() - before_keys, 4, "{keyboard:?}");
    assert!(
        keyboard[before_keys..]
            .iter()
            .all(|item| item.contains("Up("))
    );

    let pointer_before = harness.observed_pointer().len();
    let keys_before = harness.observed_keyboard().len();
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 3.0, "y": 3.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    let pointer = harness.observed_pointer();
    assert_eq!(pointer.len(), pointer_before + 1, "{pointer:?}");
    assert!(pointer.last().expect("last").contains("Move("));
    assert_eq!(harness.observed_keyboard().len(), keys_before);
}

#[tokio::test]
async fn drag_on_new_connection_resets_only_before_down() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let response = harness
        .tool_id(
            "drag",
            id,
            json!({"fromX": 0, "fromY": 0, "toX": 100, "toY": 0}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    let pointer = harness.observed_pointer();
    assert_eq!(pointer.len(), 10, "{pointer:?}");
    assert!(pointer[..3].iter().all(|item| item.contains("Up(")));
    assert!(pointer[3].contains("Down("), "{pointer:?}");
    assert!(pointer[4..9].iter().all(|item| item.contains("Move(")));
    assert!(pointer[9].contains("Up("), "{pointer:?}");
    assert!(
        !pointer[4..9].iter().any(|item| item.contains("Up(")),
        "no reset between down and the drag's own up: {pointer:?}"
    );
    let keyboard = harness.observed_keyboard();
    assert_eq!(keyboard.len(), 4, "{keyboard:?}");
    assert!(keyboard.iter().all(|item| item.contains("Up(")));
}

#[tokio::test]
async fn take_during_reset_sends_no_down() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_replies(true);
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "drag",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"fromX": 0, "fromY": 0, "toX": 100, "toY": 0}),
        ),
    );
    wait_until(
        || async { (!harness.observed_pointer().is_empty()).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    let response = task.await.expect("drag task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    let at_pointer = harness.observed_pointer().len();
    let at_keyboard = harness.observed_keyboard().len();
    assert!(at_pointer <= 1, "at most the first reset Up: {at_pointer}");
    assert_eq!(at_keyboard, 0, "no reset key Up before the reply");
    proxy.hold_replies(false);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        harness.observed_pointer().len(),
        at_pointer,
        "nothing arrives after take answered: {:?}",
        harness.observed_pointer()
    );
    assert_eq!(harness.observed_keyboard().len(), at_keyboard);
    assert!(
        !harness
            .observed_pointer()
            .iter()
            .any(|item| item.contains("Down("))
    );
}

#[tokio::test]
async fn frozen_list_windows_times_out_and_reconnects() {
    let (harness, proxy, id) = frozen_harness(
        Duration::from_millis(250),
        Duration::from_millis(500),
        Duration::from_millis(100),
    )
    .await;
    let baseline = grpc_requests(&harness);
    proxy.hold_replies(true);
    let started = Instant::now();
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        harness.tool_id("list_windows", id, json!({})),
    )
    .await
    .expect("frozen list_windows ends");
    assert_json(&response, 500, &error_body("backend_failed", TIMEOUT_ERROR));
    assert!(started.elapsed() >= Duration::from_millis(200));
    assert_eq!(grpc_requests(&harness) - baseline, 1, "sent once");
    assert_eq!(connects(&harness, id), 1);
    proxy.hold_replies(false);
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        harness.tool_id("list_windows", id, json!({})),
    )
    .await
    .expect("next list_windows ends");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(connects(&harness, id), 2);
}

#[tokio::test]
async fn frozen_screenshot_times_out_and_reconnects() {
    let (harness, proxy, id) = frozen_harness(
        Duration::from_millis(250),
        Duration::from_millis(500),
        Duration::from_millis(100),
    )
    .await;
    let baseline = grpc_requests(&harness);
    proxy.hold_replies(true);
    let started = Instant::now();
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        harness.tool_id("screenshot", id, json!({})),
    )
    .await
    .expect("frozen screenshot ends");
    assert_json(&response, 500, &error_body("backend_failed", TIMEOUT_ERROR));
    assert!(started.elapsed() >= Duration::from_millis(200));
    assert_eq!(grpc_requests(&harness) - baseline, 1, "sent once");
    assert_eq!(connects(&harness, id), 1);
    proxy.hold_replies(false);
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        harness.tool_id("screenshot", id, json!({})),
    )
    .await
    .expect("next screenshot ends");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(connects(&harness, id), 2);
}

#[tokio::test]
async fn frozen_click_times_out_reconnects_and_lets_another_agent_in() {
    let (harness, proxy, id) = frozen_harness(
        Duration::from_millis(250),
        Duration::from_millis(500),
        Duration::from_millis(100),
    )
    .await;
    let response = harness
        .tool_id("move_mouse", id, json!({"x": 1.0, "y": 1.0}))
        .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert_eq!(connects(&harness, id), 1);
    let before_click = harness
        .observed_pointer()
        .iter()
        .filter(|item| item.contains("Click("))
        .count();
    proxy.hold_replies(true);
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "click",
        body(
            &id.to_string(),
            agent("agent-a", "Agent A"),
            json!({"x": 10.0, "y": 20.0}),
        ),
    );
    wait_until(
        || async {
            (harness
                .observed_pointer()
                .iter()
                .filter(|item| item.contains("Click("))
                .count()
                > before_click)
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let busy = harness
        .tool(
            "move_mouse",
            json!({"id": id.to_string()}),
            agent("agent-b", "Agent B"),
            json!({"x": 2.0, "y": 2.0}),
        )
        .await;
    assert_json(
        &busy,
        409,
        &error_body("space_busy", "Another agent is changing the space."),
    );
    let response = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("frozen click ends")
        .expect("click task");
    assert_json(&response, 500, &error_body("backend_failed", TIMEOUT_ERROR));
    assert_eq!(
        harness
            .observed_pointer()
            .iter()
            .filter(|item| item.contains("Click("))
            .count(),
        before_click + 1,
        "the click was sent once"
    );
    harness
        .clock
        .advance(pasokon_core::WRITER_HOLD_MS.saturating_add(1));
    proxy.hold_replies(false);
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        harness.tool(
            "move_mouse",
            json!({"id": id.to_string()}),
            agent("agent-b", "Agent B"),
            json!({"x": 3.0, "y": 3.0}),
        ),
    )
    .await
    .expect("change after frozen click ends");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(connects(&harness, id), 2);
}

#[tokio::test]
async fn frozen_launch_app_times_out_at_launch_limit_and_reconnects() {
    let (harness, proxy, id) = frozen_harness(
        Duration::from_millis(250),
        Duration::from_millis(500),
        Duration::from_millis(100),
    )
    .await;
    let baseline = grpc_requests(&harness);
    proxy.hold_after_request(b"chromium");
    let started = Instant::now();
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        harness.tool_id("launch_app", id, json!({"name": "chromium"})),
    )
    .await
    .expect("frozen launch_app ends");
    assert_json(&response, 500, &error_body("backend_failed", TIMEOUT_ERROR));
    assert!(
        started.elapsed() >= Duration::from_millis(450),
        "launch_app used its longer limit: {:?}",
        started.elapsed()
    );
    assert_eq!(
        grpc_requests(&harness) - baseline,
        2,
        "list and launch sent once each"
    );
    assert_eq!(connects(&harness, id), 1);
    assert_eq!(
        observed_windows(&harness)
            .iter()
            .filter(|line| line.starts_with("launch chromium"))
            .count(),
        1
    );
    proxy.hold_replies(false);
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        harness.tool_id("get_screen_size", id, json!({})),
    )
    .await
    .expect("next call ends");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(connects(&harness, id), 2);
    assert_eq!(
        observed_windows(&harness)
            .iter()
            .filter(|line| line.starts_with("launch chromium"))
            .count(),
        1
    );
}

#[tokio::test]
async fn caller_gone_while_launch_app_waits_for_a_person_never_launches() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let epoch = harness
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
    let payload = body(
        &id.to_string(),
        agent("agent-a", "Agent A"),
        json!({"name": "chromium"}),
    );
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/launch_app",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(200)).await;
    harness.hub.hand_back(id, epoch, None).expect("hand back");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !observed_windows(&harness)
            .iter()
            .any(|line| line.starts_with("launch")),
        "{:?}",
        observed_windows(&harness)
    );
}
