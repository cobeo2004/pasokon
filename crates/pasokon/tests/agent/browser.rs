use std::time::{Duration, Instant};

use cua_spacesd_client::testing::{Fault, FaultProxy};
use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::http;
use super::support::browser::{self, HeldHelper, end_event, field_bytes, start_event};
use super::support::calls::{body, spawn_tool, started_count};
use super::support::grpc_web::{self, GrpcWebServer, Reply};
use super::support::{Harness, agent, assert_json, calls, error_body, wait_until};

const INVALID: &str = "The request is not valid.";
const NO_PAGE: &str = "The page could not be opened.";
const NO_ELEMENT: &str = "There is no such element on the page.";
const TAB_GONE: &str = "That tab is not open any more.";
const COVERED: &str = "Something covers that element.";
const NO_ANSWER: &str = "The page does not answer. It may show a dialog: take a screenshot.";
const FAILED: &str = "The desktop could not do that.";
const MISSING: &str = "0000000000000000";
const TAB: &str = "0123456789ABCDEF0123456789ABCDEF";
const TAB2: &str = "FEDCBA9876543210FEDCBA9876543210";
const MAX_ANSWER: usize = 8 * 1024 * 1024;

fn ok_answer(result: Value) -> Value {
    json!({"ok": true, "result": result})
}

fn open_answer(url: &str, title: &str) -> Value {
    ok_answer(json!({"tabId": TAB, "url": url, "title": title, "loading": false}))
}

async fn tool(
    harness: &super::support::Harness,
    id: pasokon_core::SpaceId,
    name: &str,
    args: Value,
) -> http::Response {
    harness.tool_id(name, id, args).await
}

async fn missing(harness: &Harness, name: &str, args: Value) {
    let response = harness
        .tool(name, json!({"id": MISSING}), agent("a", "A"), args)
        .await;
    assert_json(
        &response,
        404,
        &error_body("space_not_found", "Space not found."),
    );
}

async fn invalid(harness: &Harness, id: SpaceId, name: &str, args: Value) {
    let response = harness
        .tool(name, json!({"id": id.to_string()}), agent("a", "A"), args)
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
}

async fn call_answer(
    harness: &super::support::Harness,
    id: pasokon_core::SpaceId,
    name: &str,
    args: Value,
    answer: Value,
) -> http::Response {
    browser::answers(harness, vec![answer]);
    tool(harness, id, name, args).await
}

#[tokio::test]
async fn browser_answers_keep_their_shapes_and_helper_command_is_fixed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let elements = json!([
        {"selector": "#name", "role": "textbox", "name": "Name", "value": "Ada", "x": 1.0, "y": 2.0, "width": 30.0, "height": 20.0},
        {"selector": "#pw", "role": "password", "name": "Password", "value": null, "x": 5.0, "y": 6.0, "width": 40.0, "height": 20.0}
    ]);
    let state = ok_answer(json!({
        "tabs": [{"tabId": TAB, "title": "Form", "url": "http://example.test/"},
                 {"tabId": TAB2, "title": "Two", "url": "http://example.test/two"}],
        "page": {"tabId": TAB, "url": "http://example.test/", "title": "Form", "loading": false,
                 "text": "Hello", "elements": elements, "truncated": false}
    }));
    browser::answers(
        &harness,
        vec![
            open_answer("http://example.test/", "Form"),
            state.clone(),
            ok_answer(json!({"x": 12.5, "y": 34.0})),
            ok_answer(json!({})),
            ok_answer(json!({"value": {"a": [1, true, null]}})),
            ok_answer(json!({"error": "Error: boom"})),
        ],
    );
    let response = tool(
        &harness,
        id,
        "browser_open",
        json!({"url": "http://example.test/"}),
    )
    .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "tabId": TAB, "url": "http://example.test/", "title": "Form", "loading": false
        }}),
    );
    let response = tool(&harness, id, "browser_state", json!({})).await;
    assert_json(&response, 200, &json!({"result": state["result"]}));
    let response = tool(&harness, id, "browser_click", json!({"selector": "#go"})).await;
    assert_json(&response, 200, &json!({"result": {"x": 12.5, "y": 34.0}}));
    let response = tool(&harness, id, "browser_type", json!({"text": "hi"})).await;
    assert_json(&response, 200, &json!({"result": {}}));
    let response = tool(&harness, id, "browser_eval", json!({"script": "1"})).await;
    assert_json(
        &response,
        200,
        &json!({"result": {"value": {"a": [1, true, null]}}}),
    );
    let response = tool(
        &harness,
        id,
        "browser_eval",
        json!({"script": "throw new Error('boom')"}),
    )
    .await;
    assert_json(&response, 200, &json!({"result": {"error": "Error: boom"}}));

    let started = harness.mock.state.started_processes();
    assert_eq!(started.len(), 6);
    for request in &started {
        let config = request.config.as_ref().expect("config");
        assert_eq!(config.command, "python3");
        assert_eq!(config.args.len(), 3);
        assert_eq!(config.args[0], "-I");
        assert_eq!(config.args[1], "-c");
        assert!(config.args[2].contains("def main"));
        assert_eq!(config.cwd, "");
        assert_eq!(config.timeout.as_ref().map(|t| t.seconds), Some(30));
        assert!(request.stdin);
        assert!(request.kill_on_disconnect);
        assert!(!request.tag.is_empty());
    }
}

#[tokio::test]
async fn browser_arguments_inside_and_outside_limits() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let prefix = "https://example.test/";
    let max_url = format!("{prefix}{}", "a".repeat(8192 - prefix.len()));
    let too_long_url = format!("{max_url}a");
    missing(
        &harness,
        "browser_open",
        json!({"url": "about:blank", "newTab": false}),
    )
    .await;
    missing(
        &harness,
        "browser_open",
        json!({"url": "http://example.test/"}),
    )
    .await;
    missing(&harness, "browser_open", json!({"url": max_url})).await;
    for args in [
        json!({"url": ""}),
        json!({"url": "ftp://example.test/"}),
        json!({"url": "file:///etc/passwd"}),
        json!({"url": "http:/example.test"}),
        json!({"url": "about:blankx"}),
        json!({"url": "http://example.test/\n"}),
        json!({"url": "http://example.test/\u{0}"}),
        json!({"url": "http://example.test/\u{7f}"}),
        json!({"url": too_long_url}),
        json!({"url": "about:blank", "newTab": "yes"}),
        json!({"url": "about:blank", "extra": true}),
    ] {
        invalid(&harness, id, "browser_open", args).await;
    }
    missing(&harness, "browser_state", json!({})).await;
    missing(&harness, "browser_state", json!({"tabId": TAB})).await;
    for args in [
        json!({"tabId": "abc"}),
        json!({"tabId": "0123456789abcdef0123456789abcdef"}),
        json!({"tabId": "G123456789ABCDEF0123456789ABCDEF"}),
        json!({"tabId": 7}),
        json!({"tabId": TAB, "extra": 1}),
    ] {
        invalid(&harness, id, "browser_state", args).await;
    }
    missing(&harness, "browser_click", json!({"selector": "#a"})).await;
    missing(
        &harness,
        "browser_click",
        json!({"tabId": TAB, "x": 1.5, "y": -2.0, "button": "middle", "count": 3}),
    )
    .await;
    for args in [
        json!({}),
        json!({"selector": ""}),
        json!({"selector": "#a", "x": 1, "y": 2}),
        json!({"selector": "#a", "x": 1}),
        json!({"x": 1}),
        json!({"x": 1, "y": 2, "count": 0}),
        json!({"x": 1, "y": 2, "count": 4}),
        json!({"x": 1, "y": 2, "button": "back"}),
        json!({"x": "1", "y": 2}),
        json!({"tabId": "nope", "selector": "#a"}),
        json!({"selector": "#a", "extra": 1}),
    ] {
        invalid(&harness, id, "browser_click", args).await;
    }
    missing(&harness, "browser_type", json!({"text": "a"})).await;
    missing(&harness, "browser_type", json!({"text": ""})).await;
    missing(
        &harness,
        "browser_type",
        json!({"text": "a".repeat(10_000), "selector": "#a", "clear": true, "submit": true}),
    )
    .await;
    for args in [
        json!({"text": "a".repeat(10_001)}),
        json!({"text": "a", "selector": ""}),
        json!({"text": "a", "clear": "yes"}),
        json!({"text": "a", "submit": 1}),
        json!({"text": "a", "tabId": "nope"}),
        json!({"text": "a", "extra": 1}),
    ] {
        invalid(&harness, id, "browser_type", args).await;
    }
    missing(&harness, "browser_eval", json!({"script": ""})).await;
    missing(
        &harness,
        "browser_eval",
        json!({"script": "a".repeat(32_768), "tabId": TAB}),
    )
    .await;
    for args in [
        json!({"script": "a".repeat(32_769)}),
        json!({"script": "1", "tabId": "nope"}),
        json!({"script": "1", "extra": 1}),
    ] {
        invalid(&harness, id, "browser_eval", args).await;
    }
    assert_eq!(
        started_count(&harness),
        0,
        "no helper started for missing spaces or bad args"
    );
}

#[tokio::test]
async fn browser_refusals_and_broken_answers_are_fixed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    for (name, args, code, status, message) in [
        (
            "browser_open",
            json!({"url": "http://example.test/"}),
            "no_page",
            400,
            NO_PAGE,
        ),
        ("browser_state", json!({}), "tab_gone", 400, TAB_GONE),
        (
            "browser_click",
            json!({"selector": "#x"}),
            "no_element",
            400,
            NO_ELEMENT,
        ),
        (
            "browser_type",
            json!({"selector": "#x", "text": "a"}),
            "bad_selector",
            400,
            INVALID,
        ),
        (
            "browser_click",
            json!({"selector": "#x"}),
            "covered",
            400,
            COVERED,
        ),
        ("browser_state", json!({}), "no_answer", 500, NO_ANSWER),
        (
            "browser_eval",
            json!({"script": "1"}),
            "value_too_large",
            413,
            "The file is too large.",
        ),
    ] {
        let answer = json!({"ok": false, "error": code});
        let response = call_answer(&harness, id, name, args, answer).await;
        assert_json(
            &response,
            status,
            &error_body(
                if status == 400 {
                    "invalid_input"
                } else if status == 413 {
                    "file_too_large"
                } else {
                    "backend_failed"
                },
                message,
            ),
        );
    }
    let response = call_answer(
        &harness,
        id,
        "browser_eval",
        json!({"script": "1"}),
        ok_answer(json!({"error": "e".repeat(501)})),
    )
    .await;
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
    for raw in [b"not json".to_vec(), Vec::new(), b"{\"ok\":true}".to_vec()] {
        browser::raw_answers(&harness, vec![raw]);
        let response = tool(&harness, id, "browser_state", json!({})).await;
        assert_json(&response, 500, &error_body("backend_failed", FAILED));
    }
    browser::raw_answers(&harness, vec![vec![b'x'; MAX_ANSWER + 1]]);
    let response = tool(&harness, id, "browser_state", json!({})).await;
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
    let response = call_answer(
        &harness,
        id,
        "browser_open",
        json!({"url": "about:blank"}),
        ok_answer(json!({"tabId": "short", "url": "about:blank", "title": "", "loading": false})),
    )
    .await;
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
    let response = call_answer(
        &harness,
        id,
        "browser_state",
        json!({}),
        ok_answer(
            json!({"tabs": [], "page": {"tabId": TAB, "url": "u", "title": "t", "loading": false,
            "text": "a".repeat(32 * 1024 + 1), "elements": [], "truncated": true}}),
        ),
    )
    .await;
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
    let response = call_answer(
        &harness,
        id,
        "browser_eval",
        json!({"script": "1"}),
        ok_answer(json!({"value": "v".repeat(64 * 1024 + 1)})),
    )
    .await;
    assert_json(
        &response,
        413,
        &error_body("file_too_large", "The file is too large."),
    );
}

#[tokio::test]
async fn browser_stdin_carries_request_and_arguments_hold_nothing_private() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let secret = "s3cr3t-script-value";
    let script = format!("// {secret}\n1");
    let answer = serde_json::to_vec(&ok_answer(json!({"value": 123}))).unwrap();
    let starts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let inputs = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let closes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (starts_c, inputs_c, closes_c) = (starts.clone(), inputs.clone(), closes.clone());
    let server = GrpcWebServer::start(move |path, payload| {
        if path.ends_with("/StartProcess") {
            starts_c.lock().unwrap().push(payload.to_vec());
            return Reply::ok(vec![
                start_event(4242),
                super::support::browser::data_event(0, &answer),
                end_event(Some(0)),
            ]);
        }
        if path.ends_with("/SendInput") {
            inputs_c.lock().unwrap().push(payload.to_vec());
            return Reply::ok(vec![Vec::new()]);
        }
        if path.ends_with("/CloseStdin") {
            closes_c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return Reply::ok(vec![Vec::new()]);
        }
        Reply::error(12)
    })
    .await;
    let client = grpc_web::client(&server.url()).await;
    harness.fake.set_client(id, client);
    let response = tool(
        &harness,
        id,
        "browser_eval",
        json!({"tabId": TAB, "script": script}),
    )
    .await;
    assert_json(&response, 200, &json!({"result": {"value": 123}}));
    let starts = starts.lock().unwrap().clone();
    assert_eq!(starts.len(), 1);
    assert!(!grpc_web::contains(&starts[0], secret.as_bytes()));
    let inputs = inputs.lock().unwrap().clone();
    assert_eq!(inputs.len(), 1);
    let process_input = field_bytes(&inputs[0], 2).expect("ProcessInput");
    let stdin = field_bytes(process_input, 1).expect("stdin bytes");
    let request: Value = serde_json::from_slice(stdin).expect("stdin JSON");
    assert_eq!(
        request,
        json!({"tool": "eval", "tabId": TAB, "script": script})
    );
    assert_eq!(closes.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn browser_dropped_answer_bytes_are_backend_failed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let server = GrpcWebServer::start(move |path, _payload| {
        if path.ends_with("/StartProcess") {
            return Reply::ok(vec![
                start_event(4242),
                super::support::browser::data_event(0, b"{\"ok\":true,"),
                super::support::browser::data_event(20, b"\"result\":{}}"),
                end_event(Some(0)),
            ]);
        }
        if path.ends_with("/SendInput") || path.ends_with("/CloseStdin") {
            return Reply::ok(vec![Vec::new()]);
        }
        Reply::error(12)
    })
    .await;
    let client = grpc_web::client(&server.url()).await;
    harness.fake.set_client(id, client);
    let response = tool(&harness, id, "browser_eval", json!({"script": "1"})).await;
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
}

#[tokio::test]
async fn browser_tools_take_the_input_turn_while_state_reads_alongside() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    browser::answers(
        &harness,
        vec![
            ok_answer(json!({"tabs": [], "page": null})),
            ok_answer(json!({"x": 1.0, "y": 2.0})),
        ],
    );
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
    calls::drag_going(&harness, 2).await;
    let state = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "browser_state",
        body(&id.to_string(), "a", json!({})),
    );
    wait_until(
        || async { (started_count(&harness) >= 1).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
    let click = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "browser_click",
        body(&id.to_string(), "a", json!({"selector": "#go"})),
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(started_count(&harness), 1, "click waits for the drag turn");
    let drag_response = drag.await.expect("drag");
    assert_eq!(drag_response.status, 200, "body: {}", drag_response.text());
    let state_response = state.await.expect("state");
    assert_eq!(
        state_response.status,
        200,
        "body: {}",
        state_response.text()
    );
    let click_response = click.await.expect("click");
    assert_json(
        &click_response,
        200,
        &json!({"result": {"x": 1.0, "y": 2.0}}),
    );
    assert_eq!(started_count(&harness), 2);
}

#[tokio::test]
async fn browser_take_pause_close_and_caller_gone_kill_the_helper() {
    for mode in ["take", "pause", "close", "caller"] {
        let harness = super::support::start().await;
        let id = harness.create_space("Desk").await;
        let held = HeldHelper::start().await;
        let client = grpc_web::client(&held.url()).await;
        harness.fake.set_client(id, client);
        let response_task = if mode == "caller" {
            let payload = body(&id.to_string(), "a", json!({"url": "http://example.test/"}));
            let bytes = http::encode(
                "POST",
                "/v1/agent/tools/browser_open",
                &harness.agent_headers(),
                payload.as_bytes(),
            );
            let stream = http::open_and_send(harness.port(), &bytes).await;
            wait_helper(&held).await;
            drop(stream);
            None
        } else {
            let task = spawn_tool(
                harness.port(),
                harness.agent_headers(),
                "browser_open",
                body(&id.to_string(), "a", json!({"url": "http://example.test/"})),
            );
            wait_helper(&held).await;
            Some(task)
        };
        let expected = match mode {
            "take" => {
                let started = Instant::now();
                let take = harness
                    .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
                    .await;
                assert_eq!(take.status, 200, "body: {}", take.text());
                assert!(
                    started.elapsed() < Duration::from_millis(500),
                    "take took {:?}",
                    started.elapsed()
                );
                error_body("human_in_control", "Human is in control.")
            }
            "pause" => {
                harness
                    .hub
                    .pause(id, false)
                    .await
                    .expect("pause")
                    .wait()
                    .await
                    .expect("paused");
                error_body("space_not_running", "The space is not running.")
            }
            "close" => {
                harness.hub.close(Duration::from_secs(2)).await;
                error_body("daemon_not_running", "pasokon is closing.")
            }
            _ => json!(null),
        };
        if let Some(task) = response_task {
            let response = task.await.expect("task");
            assert_json(&response, 409, &expected);
        }
        wait_until(
            || async { (held.signal_count() > 0).then_some(()) },
            Duration::from_secs(3),
        )
        .await;
        let tag = held.tag().expect("start tag");
        assert!(!tag.is_empty());
        let signals = held.signals.lock().unwrap().clone();
        assert!(
            grpc_web::contains(&signals[0], tag.as_bytes()),
            "kill names the helper tag"
        );
    }
}

async fn wait_helper(held: &HeldHelper) {
    wait_until(
        || async {
            (held.start_count() > 0 && held.closes.load(std::sync::atomic::Ordering::SeqCst) > 0)
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
}

#[tokio::test]
async fn browser_take_answers_within_500ms_when_kill_cannot_finish() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let held = HeldHelper::start().await;
    let proxy = FaultProxy::start(held.addr()).await;
    let client = grpc_web::client(&proxy.url()).await;
    harness.fake.set_client(id, client);
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "browser_open",
        body(&id.to_string(), "a", json!({"url": "http://example.test/"})),
    );
    wait_helper(&held).await;
    proxy.set(Fault::Latency(Duration::from_millis(1500)));
    let started = Instant::now();
    let outcome = tokio::time::timeout(Duration::from_millis(600), harness.hub.take(id))
        .await
        .expect("take stays bounded")
        .expect("take succeeds");
    assert!(outcome.epoch > 1);
    assert!(started.elapsed() < Duration::from_millis(600));
    proxy.set(Fault::Pass);
    let response = tokio::time::timeout(Duration::from_millis(1500), task)
        .await
        .expect("browser call ends")
        .expect("task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    wait_until(
        || async { (held.signal_count() > 0).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
}

#[test]
fn helper_writes_mouse_press_and_release_in_one_send() {
    const CDP: &str = include_str!("../../src/daemon/desktop/browser/helper/cdp.py");
    let wrapper = r#"
import sys
exec(sys.stdin.read(), globals())

class FakeSock:
    def __init__(self):
        self.calls = []
        self.incoming = bytearray()
        self.timeout = None
    def settimeout(self, value):
        self.timeout = value
    def sendall(self, data):
        self.calls.append(bytes(data))
    def recv(self, count):
        if not self.incoming:
            return b""
        chunk = bytes(self.incoming[:count])
        del self.incoming[:count]
        return chunk

def frame(text):
    data = text.encode("utf-8")
    return bytes([0x81, len(data)]) + data

conn = object.__new__(Cdp)
conn.raw = bytearray()
conn.next_id = 1
conn.sock = FakeSock()
conn.sock.incoming.extend(frame('{"id":1,"result":{"first":true}}'))
conn.sock.incoming.extend(frame('{"id":2,"result":{"second":true}}'))
first, second = conn.call_pair("Input.dispatchMouseEvent", {"type":"mousePressed"},
                               "Input.dispatchMouseEvent", {"type":"mouseReleased"}, 1.0)
assert first == {"first": True} and second == {"second": True}, (first, second)
assert len(conn.sock.calls) == 1, "press and release must share one write: %d" % len(conn.sock.calls)
"#;
    use std::io::Write as _;
    let mut child = std::process::Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(wrapper)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("spawn python3");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(CDP.as_bytes())
        .expect("write cdp.py");
    let status = child.wait().expect("wait python3");
    assert!(status.success(), "python helper frame check failed");
}
