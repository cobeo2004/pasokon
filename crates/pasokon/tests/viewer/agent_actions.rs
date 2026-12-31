use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pasokon_core::SpaceId;
use serde_json::{Value, json};

use crate::http;
use crate::support::agent;
use crate::support::harness::{self, Harness};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_millis() as u64
}

fn near(value: f64, expected: f64) {
    assert!(
        (value - expected).abs() < 1e-9,
        "{value} is not near {expected}"
    );
}

fn place(action: &Value) -> (Option<f64>, Option<f64>) {
    (action["x"].as_f64(), action["y"].as_f64())
}

async fn call(harness: &Harness, id: SpaceId, name: &str, args: Value) -> http::Response {
    let response = harness.tool_id(name, id, args).await;
    assert_eq!(response.status, 200, "{name}: {}", response.text());
    response
}

#[tokio::test]
async fn pointer_tools_show_kind_place_seq_and_time() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;

    let before = now_ms();
    call(&harness, id, "click", json!({"x": 640.0, "y": 200.0})).await;
    let after = now_ms();
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "click");
    assert_eq!(action["seq"], 1);
    assert_eq!(place(&action), (Some(0.5), Some(0.25)));
    assert!(action.get("toX").is_none() && action.get("toY").is_none());
    let at = action["at"].as_u64().expect("at");
    assert!(
        at >= before && at <= after,
        "{at} outside {before}..{after}"
    );

    call(&harness, id, "move_mouse", json!({"x": 320.0, "y": 400.0})).await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "move");
    assert_eq!(action["seq"], 2);
    assert_eq!(place(&action), (Some(0.25), Some(0.5)));

    call(
        &harness,
        id,
        "scroll",
        json!({"x": 960.0, "y": 600.0, "dx": 0.0, "dy": 1.0}),
    )
    .await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "scroll");
    assert_eq!(action["seq"], 3);
    assert_eq!(place(&action), (Some(0.75), Some(0.75)));

    call(&harness, id, "click", json!({"x": -100.0, "y": 2000.0})).await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["seq"], 4);
    assert_eq!(place(&action), (Some(0.0), Some(1.0)));
}

#[tokio::test]
async fn click_kinds_cover_right_middle_double_and_triple() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    let cases = [
        ("left", 1, "click"),
        ("middle", 1, "click"),
        ("left", 2, "double_click"),
        ("left", 3, "double_click"),
        ("right", 1, "right_click"),
        ("right", 2, "right_click"),
        ("right", 3, "right_click"),
    ];
    for (index, (button, count, expected)) in cases.into_iter().enumerate() {
        call(
            &harness,
            id,
            "click",
            json!({"x": 100.0, "y": 100.0, "button": button, "count": count}),
        )
        .await;
        let action = agent::one(&mut stream).await;
        assert_eq!(action["kind"], expected, "{button} {count}");
        assert_eq!(action["seq"], index as u64 + 1);
    }
}

#[tokio::test]
async fn drag_shows_one_action_with_both_ends() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    call(
        &harness,
        id,
        "drag",
        json!({"fromX": 100.0, "fromY": 100.0, "toX": 300.0, "toY": 200.0}),
    )
    .await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "drag");
    assert_eq!(action["seq"], 1);
    near(action["x"].as_f64().expect("x"), 100.0 / 1280.0);
    near(action["y"].as_f64().expect("y"), 100.0 / 800.0);
    near(action["toX"].as_f64().expect("toX"), 300.0 / 1280.0);
    near(action["toY"].as_f64().expect("toY"), 200.0 / 800.0);
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none(),
        "moves and up show nothing"
    );
}

#[tokio::test]
async fn type_and_key_use_the_last_place_or_null() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    call(&harness, id, "type_text", json!({"text": "abc"})).await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "type");
    assert_eq!(action["seq"], 1);
    assert_eq!(place(&action), (None, None));

    call(&harness, id, "move_mouse", json!({"x": 640.0, "y": 400.0})).await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "move");
    assert_eq!(action["seq"], 2);

    call(&harness, id, "type_text", json!({"text": "abc"})).await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "type");
    assert_eq!(action["seq"], 3);
    assert_eq!(place(&action), (Some(0.5), Some(0.5)));

    let before = harness.front.state.keyboards.lock().unwrap().len();
    call(&harness, id, "press_key", json!({"key": "a", "repeat": 3})).await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "key");
    assert_eq!(action["seq"], 4);
    assert_eq!(place(&action), (Some(0.5), Some(0.5)));
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none(),
        "repeats show only once"
    );
    let after = harness.front.state.keyboards.lock().unwrap().len();
    assert_eq!(after - before, 3, "all three repeats reached the desktop");
}

#[tokio::test]
async fn long_type_shows_again_after_a_second() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    call(&harness, id, "move_mouse", json!({"x": 640.0, "y": 400.0})).await;
    let _ = agent::one(&mut stream).await;

    let before_keyboards = harness.front.state.keyboards.lock().unwrap().len();
    let gate = harness.front.state.delay_keyboard_at(before_keyboards + 1);
    let task = harness.spawn_tool("type_text", id, json!({"text": "a".repeat(120)}));
    agent::wait_for(|| {
        (harness.front.state.keyboards.lock().unwrap().len() > before_keyboards).then_some(())
    })
    .await;
    let first = agent::one(&mut stream).await;
    assert_eq!(first["kind"], "type");
    assert_eq!(first["seq"], 2);
    assert_eq!(place(&first), (Some(0.5), Some(0.5)));

    tokio::time::sleep(Duration::from_millis(1_100)).await;
    gate.notify_one();
    let response = task.await.expect("type task");
    assert_eq!(response.status, 200, "body: {}", response.text());
    let second = agent::one(&mut stream).await;
    assert_eq!(second["kind"], "type");
    assert_eq!(second["seq"], 3);
    assert_eq!(place(&second), (Some(0.5), Some(0.5)));
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none(),
        "the third chunk starts less than a second later"
    );
}

#[tokio::test]
async fn browser_click_and_type_show_kind_at_the_last_place() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;

    agent::push_answer(&harness, agent::ok_answer(json!({"x": 10.0, "y": 20.0})));
    call(
        &harness,
        id,
        "browser_click",
        json!({"selector": "#buy", "button": "left", "count": 1}),
    )
    .await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "click");
    assert_eq!(action["seq"], 1);
    assert_eq!(place(&action), (None, None));

    agent::push_answer(&harness, agent::ok_answer(json!({})));
    call(
        &harness,
        id,
        "browser_type",
        json!({"selector": "#field", "text": "hello"}),
    )
    .await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "type");
    assert_eq!(action["seq"], 2);
    assert_eq!(place(&action), (None, None));

    call(&harness, id, "move_mouse", json!({"x": 640.0, "y": 400.0})).await;
    let _ = agent::one(&mut stream).await;

    agent::push_answer(&harness, agent::ok_answer(json!({"x": 1.0, "y": 2.0})));
    call(
        &harness,
        id,
        "browser_click",
        json!({"selector": "#buy", "button": "right", "count": 3}),
    )
    .await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "right_click");
    assert_eq!(action["seq"], 4);
    assert_eq!(place(&action), (Some(0.5), Some(0.5)));

    agent::push_answer(&harness, agent::ok_answer(json!({})));
    call(
        &harness,
        id,
        "browser_type",
        json!({"selector": "#field", "text": "again", "clear": true}),
    )
    .await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "type");
    assert_eq!(action["seq"], 5);
    assert_eq!(place(&action), (Some(0.5), Some(0.5)));
}

#[tokio::test]
async fn reading_tools_and_person_input_show_nothing() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, viewer_id) = agent::open(&harness, id).await;

    agent::push_answer(
        &harness,
        agent::ok_answer(json!({
            "tabId": "0123456789ABCDEF0123456789ABCDEF",
            "url": "https://example.test/",
            "title": "Example",
            "loading": false
        })),
    );
    call(
        &harness,
        id,
        "browser_open",
        json!({"url": "https://example.test/"}),
    )
    .await;
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none()
    );

    agent::push_answer(&harness, agent::ok_answer(json!({"value": 7})));
    call(&harness, id, "browser_eval", json!({"script": "1 + 1"})).await;
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none()
    );

    call(&harness, id, "screenshot", json!({})).await;
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none()
    );

    call(&harness, id, "exec", json!({"command": "true"})).await;
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none()
    );

    let epoch = harness.take(id).await;
    let empty = agent::actions(&mut stream).await;
    assert!(empty.is_empty(), "takeover shows the empty list: {empty:?}");
    let response = harness
        .input(
            &viewer_id,
            epoch,
            json!([
                {"kind": "move", "x": 0.2, "y": 0.3, "mods": []},
                {"kind": "button", "button": "left", "down": true, "x": 0.2, "y": 0.3, "mods": []},
                {"kind": "button", "button": "left", "down": false, "x": 0.2, "y": 0.3, "mods": []}
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "input: {}", response.text());
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(200))
            .await
            .is_none(),
        "a person's input shows nothing"
    );
}

#[tokio::test]
async fn refused_calls_show_nothing() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;

    let response = harness
        .tool_id("click", id, json!({"x": "not a number", "y": 1.0}))
        .await;
    assert_eq!(response.status, 400, "body: {}", response.text());
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none()
    );

    let body = json!({
        "space": {"id": id.to_string()},
        "agent": {"id": "agent-a", "label": "Agent A"},
        "args": {"x": 100.0, "y": 100.0},
        "epoch": 999
    })
    .to_string();
    let response = http::request(
        harness.port(),
        "POST",
        "/v1/agent/tools/click",
        &harness.agent_headers(),
        body.as_bytes(),
    )
    .await;
    assert_eq!(response.status, 409, "body: {}", response.text());
    assert_eq!(response.json()["error"]["code"], "human_in_control");
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none()
    );

    let _ = harness.take(id).await;
    let empty = agent::actions(&mut stream).await;
    assert!(empty.is_empty());
    let response = harness
        .tool_id("click", id, json!({"x": 100.0, "y": 100.0}))
        .await;
    assert_eq!(response.status, 409, "body: {}", response.text());
    assert_eq!(response.json()["error"]["code"], "human_in_control");
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(150))
            .await
            .is_none()
    );
}

#[tokio::test]
async fn caller_gone_before_its_step_shows_nothing() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    call(&harness, id, "move_mouse", json!({"x": 10.0, "y": 10.0})).await;
    let _ = agent::one(&mut stream).await;
    let before_pointers = harness.front.state.pointers.lock().unwrap().len();
    let gate = harness.front.state.delay_pointer_at(before_pointers + 1);
    let drag = harness.spawn_tool(
        "drag",
        id,
        json!({"fromX": 100.0, "fromY": 100.0, "toX": 500.0, "toY": 500.0}),
    );
    agent::wait_for(|| {
        (harness.front.state.pointers.lock().unwrap().len() > before_pointers).then_some(())
    })
    .await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["kind"], "drag");

    let click = harness.spawn_tool("click", id, json!({"x": 200.0, "y": 200.0}));
    tokio::time::sleep(Duration::from_millis(50)).await;
    click.abort();
    let _ = click.await;
    gate.notify_one();
    let response = drag.await.expect("drag task");
    assert_eq!(response.status, 200, "body: {}", response.text());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        agent::next_actions(&mut stream, Duration::from_millis(200))
            .await
            .is_none(),
        "the gone caller's click must not show"
    );
}

const TEXT_MARKER: &str = "AGENT_POINTER_TEXT_7a2c";
const KEY_MARKER: &str = "F13";
const SELECTOR_MARKER: &str = "#AGENT_POINTER_SELECTOR_7a2c";

#[test]
fn marker_text_key_and_selector_never_reach_the_stream_or_logs() {
    if std::env::var_os("PASOKON_AGENT_POINTER_PRIVACY").is_some() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(privacy_child());
        return;
    }
    let executable = std::env::current_exe().expect("current test binary");
    let output = Command::new(executable)
        .arg("--exact")
        .arg("agent_actions::marker_text_key_and_selector_never_reach_the_stream_or_logs")
        .arg("--nocapture")
        .env("PASOKON_AGENT_POINTER_PRIVACY", "1")
        .output()
        .expect("run child test");
    assert!(
        output.status.success(),
        "child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for marker in [TEXT_MARKER, KEY_MARKER, SELECTOR_MARKER] {
        assert!(!String::from_utf8_lossy(&output.stdout).contains(marker));
        assert!(!String::from_utf8_lossy(&output.stderr).contains(marker));
    }
}

async fn privacy_child() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    let mut wire = Vec::new();
    let mut record = |value: &Value| {
        wire.extend_from_slice(serde_json::to_vec(value).expect("json").as_slice());
    };

    call(&harness, id, "type_text", json!({"text": TEXT_MARKER})).await;
    record(&agent::one(&mut stream).await);
    call(&harness, id, "press_key", json!({"key": KEY_MARKER})).await;
    record(&agent::one(&mut stream).await);

    agent::push_answer(&harness, agent::ok_answer(json!({"x": 1.0, "y": 2.0})));
    call(
        &harness,
        id,
        "browser_click",
        json!({"selector": SELECTOR_MARKER}),
    )
    .await;
    record(&agent::one(&mut stream).await);
    agent::push_answer(&harness, agent::ok_answer(json!({})));
    call(
        &harness,
        id,
        "browser_type",
        json!({"selector": SELECTOR_MARKER, "text": TEXT_MARKER}),
    )
    .await;
    record(&agent::one(&mut stream).await);

    for marker in [TEXT_MARKER, KEY_MARKER, SELECTOR_MARKER] {
        assert!(
            !wire
                .windows(marker.len())
                .any(|window| window == marker.as_bytes()),
            "{marker} reached the stream"
        );
    }
}
