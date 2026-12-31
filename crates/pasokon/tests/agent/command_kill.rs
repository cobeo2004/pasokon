use std::sync::{Arc, Mutex};
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use serde_json::json;

use super::http;
use super::support::calls::{body, wait_killed, wait_pid};
use super::support::grpc_web::{self, GrpcWebServer, Reply};
use super::support::proxy::ReplyProxy;
use super::support::{assert_json, error_body};

#[tokio::test]
async fn caller_gone_after_start_published_kills_by_tag() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request(b"sleep 300000");
    let payload = body(
        &id.to_string(),
        "agent-a",
        json!({"command": "sleep 300000", "timeoutSeconds": 600}),
    );
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/exec",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    let pid = wait_pid(&harness).await;
    proxy.hold_replies(false);
    tokio::time::sleep(Duration::from_millis(120)).await;
    proxy.clear_captured();
    drop(stream);
    wait_killed(&harness, pid).await;
    let tag = harness.mock.state.started_processes()[0].tag.clone();
    assert!(!tag.is_empty());
    let captured = proxy.captured();
    assert!(!captured.is_empty(), "a signal request went out");
    assert!(
        captured.windows(tag.len()).any(|w| w == tag.as_bytes()),
        "the signal request carried the tag"
    );
}

fn start_event(pid: u32) -> Vec<u8> {
    let mut start = Vec::new();
    grpc_web::field_varint(&mut start, 1, u64::from(pid));
    let mut event = Vec::new();
    grpc_web::field_msg(&mut event, 1, &start);
    let mut response = Vec::new();
    grpc_web::field_msg(&mut response, 1, &event);
    response
}

#[tokio::test]
async fn start_stream_ending_without_a_message_kills_by_tag() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&seen);
    let server = GrpcWebServer::start(move |path, request| {
        if path.ends_with("/SignalProcess") {
            if let Ok(mut guard) = recorded.lock() {
                guard.push(request.to_vec());
            }
            return Reply::ok(vec![Vec::new()]);
        }
        if path.ends_with("/StartProcess") {
            return Reply::ok(Vec::new());
        }
        Reply::error(12)
    })
    .await;
    harness
        .fake
        .set_client(id, grpc_web::client(&server.url()).await);
    let response = harness.tool_id("exec", id, json!({"command": "x"})).await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    let seen = seen.lock().expect("seen lock").clone();
    assert!(
        seen.iter()
            .any(|request| grpc_web::contains(request, b"pasokon-exec-")),
        "a signal by tag went out"
    );
}

#[tokio::test]
async fn exec_deadline_kills_by_tag() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&seen);
    let server = GrpcWebServer::start(move |path, request| {
        if path.ends_with("/SignalProcess") {
            if let Ok(mut guard) = recorded.lock() {
                guard.push(request.to_vec());
            }
            return Reply::ok(vec![Vec::new()]);
        }
        if path.ends_with("/StartProcess") {
            return Reply::hold(vec![start_event(4242)]);
        }
        Reply::error(12)
    })
    .await;
    harness
        .fake
        .set_client(id, grpc_web::client(&server.url()).await);
    let response = harness
        .tool_id("exec", id, json!({"command": "x", "timeoutSeconds": 1}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "exitCode": null,
            "signal": null,
            "timedOut": true,
            "stdout": "",
            "stderr": "",
            "truncated": false,
            "droppedBytes": 0,
        }}),
    );
    let seen = seen.lock().expect("seen lock").clone();
    assert!(
        seen.iter()
            .any(|request| grpc_web::contains(request, b"pasokon-exec-")),
        "the deadline signal carried the tag"
    );
}
