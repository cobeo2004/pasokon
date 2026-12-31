use std::sync::{Arc, Mutex};

use serde_json::json;

use super::support::grpc_web::{self, Reply};
use super::support::{assert_json, error_body};

fn start_event(pid: u32) -> Vec<u8> {
    start_event_at(pid, 0, 0)
}

fn start_event_at(pid: u32, scrollback_start: u64, output_end: u64) -> Vec<u8> {
    let mut start = Vec::new();
    grpc_web::field_varint(&mut start, 1, u64::from(pid));
    if scrollback_start != 0 {
        grpc_web::field_varint(&mut start, 4, scrollback_start);
    }
    if output_end != 0 {
        grpc_web::field_varint(&mut start, 5, output_end);
    }
    let mut event = Vec::new();
    grpc_web::field_msg(&mut event, 1, &start);
    let mut response = Vec::new();
    grpc_web::field_msg(&mut response, 1, &event);
    response
}

fn data_event(offset: u64, stdout: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    grpc_web::field_varint(&mut data, 1, offset);
    grpc_web::field_bytes(&mut data, 2, stdout);
    let mut event = Vec::new();
    grpc_web::field_msg(&mut event, 2, &data);
    let mut response = Vec::new();
    grpc_web::field_msg(&mut response, 1, &event);
    response
}

fn end_event(code: Option<i32>, error: Option<&str>, signal_number: Option<i32>) -> Vec<u8> {
    let mut end = Vec::new();
    if let Some(code) = code {
        grpc_web::field_varint(&mut end, 1, code as u64);
    }
    if let Some(error) = error {
        grpc_web::field_bytes(&mut end, 4, error.as_bytes());
    }
    if let Some(number) = signal_number {
        grpc_web::field_varint(&mut end, 7, number as u64);
    }
    let mut event = Vec::new();
    grpc_web::field_msg(&mut event, 3, &end);
    let mut response = Vec::new();
    grpc_web::field_msg(&mut response, 1, &event);
    response
}

type Seen = Arc<Mutex<Vec<Vec<u8>>>>;
type SignalHandler = Box<dyn Fn(&str, &[u8]) -> Reply + Send + Sync>;

fn signals() -> (Seen, SignalHandler) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&seen);
    let large = 1024 * 1024usize;
    let handler = move |path: &str, request: &[u8]| {
        if path.ends_with("/SignalProcess") {
            if let Ok(mut guard) = recorded.lock() {
                guard.push(request.to_vec());
            }
            return Reply::ok(vec![Vec::new()]);
        }
        if path.ends_with("/ConnectProcess") {
            return Reply::error(5);
        }
        if !path.ends_with("/StartProcess") {
            return Reply::error(12);
        }
        if grpc_web::contains(request, b"code127") {
            return Reply::ok(vec![
                start_event(4242),
                end_event(Some(127), Some("SENSITIVE desktop text"), None),
            ]);
        }
        if grpc_web::contains(request, b"onlyerror") {
            return Reply::ok(vec![
                start_event(4242),
                end_event(None, Some("SENSITIVE desktop text"), None),
            ]);
        }
        if grpc_web::contains(request, b"noexit") {
            return Reply::ok(vec![start_event(4242)]);
        }
        if grpc_web::contains(request, b"lostbefore") {
            let three_mib = 3 * 1024 * 1024;
            return Reply::ok(vec![
                start_event_at(4242, three_mib, three_mib),
                end_event(Some(0), None, None),
            ]);
        }
        if grpc_web::contains(request, b"smallgap") {
            return Reply::ok(vec![
                start_event(4242),
                data_event(0, b"hello"),
                data_event(10, b"world"),
                end_event(Some(0), None, None),
            ]);
        }
        if grpc_web::contains(request, b"dropped") {
            let total = 3 * large;
            let dropped = 2000usize;
            let first = vec![b'a'; large];
            let second_len = total - large - dropped;
            let second = vec![b'b'; second_len];
            return Reply::ok(vec![
                start_event(4242),
                data_event(0, &first),
                data_event((large + dropped) as u64, &second),
                end_event(Some(0), None, None),
            ]);
        }
        Reply::ok(vec![start_event(4242), end_event(Some(0), None, None)])
    };
    (seen, Box::new(handler))
}

async fn fake_space(
    harness: &super::support::Harness,
) -> (
    pasokon_core::SpaceId,
    Arc<Mutex<Vec<Vec<u8>>>>,
    grpc_web::GrpcWebServer,
) {
    let id = harness.create_space("Desk").await;
    let (seen, handler) = signals();
    let server = grpc_web::GrpcWebServer::start(handler).await;
    let client = grpc_web::client(&server.url()).await;
    harness.fake.set_client(id, client);
    (id, seen, server)
}

#[tokio::test]
async fn exec_exit_error_only_is_desktop_failed_without_text() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let response = harness
        .tool_id("exec", id, json!({"command": "unknown-secret"}))
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    let text = response.text();
    assert!(!text.contains("unknown-secret"), "{text}");
    assert!(!text.contains("executable not found"), "{text}");
}

#[tokio::test]
async fn exec_code_127_with_error_stays_a_result() {
    let harness = super::support::start().await;
    let (id, _seen, _server) = fake_space(&harness).await;
    let response = harness
        .tool_id("exec", id, json!({"command": "code127"}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "exitCode": 127,
            "signal": null,
            "timedOut": false,
            "stdout": "",
            "stderr": "",
            "truncated": false,
            "droppedBytes": 0,
        }}),
    );
    let text = response.text();
    assert!(!text.contains("SENSITIVE"), "{text}");
}

#[tokio::test]
async fn exec_stream_ending_without_an_exit_is_backend_failed_and_stops_by_tag() {
    let harness = super::support::start().await;
    let (id, seen, _server) = fake_space(&harness).await;
    let response = harness
        .tool_id("exec", id, json!({"command": "noexit"}))
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    let seen = seen.lock().expect("seen lock").clone();
    assert!(
        seen.iter()
            .any(|request| grpc_web::contains(request, b"pasokon-exec-")),
        "stop killed by tag"
    );
}

#[tokio::test]
async fn exec_dropped_output_sets_dropped_bytes_and_truncated() {
    let harness = super::support::start().await;
    let (id, _seen, _server) = fake_space(&harness).await;
    let response = harness
        .tool_id("exec", id, json!({"command": "dropped"}))
        .await;
    assert_eq!(response.status, 200);
    let result = response.json()["result"].clone();
    assert_eq!(result["exitCode"], 0);
    assert_eq!(result["droppedBytes"], 2000);
    assert_eq!(result["truncated"], true);
    assert!(result["stdout"].as_str().unwrap_or("").len() < 70_000);
}

#[tokio::test]
async fn exec_output_lost_before_start_reply_is_counted() {
    let harness = super::support::start().await;
    let (id, _seen, _server) = fake_space(&harness).await;
    let response = harness
        .tool_id("exec", id, json!({"command": "lostbefore"}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = response.json()["result"].clone();
    assert_eq!(
        result["droppedBytes"].as_u64().expect("droppedBytes"),
        3 * 1024 * 1024
    );
    assert_eq!(result["truncated"], true);
    assert_eq!(result["stdout"], "");
    assert_eq!(result["stderr"], "");
}

#[tokio::test]
async fn exec_small_output_gap_sets_truncated_without_cutting_text() {
    let harness = super::support::start().await;
    let (id, _seen, _server) = fake_space(&harness).await;
    let response = harness
        .tool_id("exec", id, json!({"command": "smallgap"}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = response.json()["result"].clone();
    assert_eq!(result["stdout"], "helloworld");
    assert_eq!(result["droppedBytes"], 5);
    assert_eq!(result["truncated"], true);
}
