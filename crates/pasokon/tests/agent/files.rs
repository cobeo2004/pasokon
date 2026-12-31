use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine as _;
use cua_spacesd_client::SpacesdClient;
use pasokon_core::Limits;
use serde_json::json;

use super::results::check_result;
use super::support::proxy::ReplyProxy;
use super::support::{Harness, assert_json, error_body, wait_until};

const TOO_LARGE: &str = "The file is too large.";

fn set_limit(harness: &Harness, bytes: u64) {
    harness
        .hub
        .set_limits(Limits {
            max_file_bytes: bytes,
            ..Limits::default()
        })
        .expect("set limits");
}

#[tokio::test]
async fn fs_write_and_read_utf8_and_base64_are_exact() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let text = "héllo wörld";
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/notes/héllo.txt", "content": text}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": text.len()}}));
    check_result("fs_write", &response.json()["result"]);
    assert_eq!(
        harness.mock.state.file("/home/cua/notes/héllo.txt"),
        Some(text.as_bytes().to_vec())
    );
    assert_eq!(
        harness.mock.state.file_owner("/home/cua/notes/héllo.txt"),
        Some("cua".to_string())
    );
    assert_eq!(harness.mock.state.sudo_runs.load(Ordering::Relaxed), 0);
    assert!(
        harness
            .mock
            .state
            .observed
            .run_as_of("Stat", "/home/cua/notes/héllo.txt")
            .is_empty()
    );

    let response = harness
        .tool_id("fs_read", id, json!({"path": "/home/cua/notes/héllo.txt"}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"content": text, "encoding": "utf8", "size": text.len()}}),
    );
    check_result("fs_read", &response.json()["result"]);
    assert_eq!(
        harness
            .mock
            .state
            .observed
            .run_as_of("ReadFile", "/home/cua/notes/héllo.txt"),
        vec!["".to_string()]
    );
    assert_eq!(
        harness
            .mock
            .state
            .observed
            .run_as_of("Stat", "/home/cua/notes/héllo.txt"),
        vec!["".to_string()]
    );

    let raw = vec![0xffu8, 0x00, 0xfe, 0x80];
    let encoded = base64::engine::general_purpose::STANDARD.encode(&raw);
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/bin.dat", "content": encoded, "encoding": "base64"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 4}}));
    assert_eq!(
        harness.mock.state.file("/home/cua/bin.dat"),
        Some(raw.clone())
    );
    let response = harness
        .tool_id("fs_read", id, json!({"path": "/home/cua/bin.dat"}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"content": encoded, "encoding": "base64", "size": 4}}),
    );
}

#[tokio::test]
async fn fs_read_and_write_limits_inside_and_outside() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let max = 1024 * 1024;
    let content = "a".repeat(max);
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/max.txt", "content": content}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": max}}));
    let response = harness
        .tool_id("fs_read", id, json!({"path": "/home/cua/max.txt"}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["result"]["size"], max);

    let too_long = "a".repeat(max + 1);
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/too.txt", "content": too_long}),
        )
        .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
    assert_eq!(harness.mock.state.file("/home/cua/too.txt"), None);

    let raw = vec![7u8; max + 1];
    let encoded = base64::engine::general_purpose::STANDARD.encode(&raw);
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/too.bin", "content": encoded, "encoding": "base64"}),
        )
        .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));

    harness
        .mock
        .state
        .put_file("/home/cua/big.txt", vec![b'b'; max + 1]);
    let response = harness
        .tool_id("fs_read", id, json!({"path": "/home/cua/big.txt"}))
        .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));

    set_limit(&harness, 10);
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/small.txt", "content": "0123456789"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 10}}));
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/big2.txt", "content": "0123456789x"}),
        )
        .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
    harness
        .mock
        .state
        .put_file("/home/cua/ten.txt", b"0123456789".to_vec());
    let response = harness
        .tool_id("fs_read", id, json!({"path": "/home/cua/ten.txt"}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    harness
        .mock
        .state
        .put_file("/home/cua/eleven.txt", b"0123456789x".to_vec());
    let response = harness
        .tool_id("fs_read", id, json!({"path": "/home/cua/eleven.txt"}))
        .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
}

#[tokio::test]
async fn fs_read_stops_at_limit_plus_one_when_the_file_grows() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    set_limit(&harness, 10);
    harness
        .mock
        .state
        .put_file("/home/cua/grow/target.txt", b"12345".to_vec());
    proxy.hold_after_request(b"grow/target.txt");
    let task = {
        let port = harness.port();
        let headers = harness.agent_headers();
        let body = json!({
            "space": {"id": id.to_string()},
            "agent": {"id": "agent-a", "label": "Agent A"},
            "args": {"path": "/home/cua/grow/target.txt"}
        })
        .to_string();
        tokio::spawn(async move {
            super::http::request(
                port,
                "POST",
                "/v1/agent/tools/fs_read",
                &headers,
                body.as_bytes(),
            )
            .await
        })
    };
    wait_until(
        || async {
            (!harness
                .mock
                .state
                .observed
                .run_as_of("Stat", "/home/cua/grow/target.txt")
                .is_empty())
            .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    harness
        .mock
        .state
        .put_file("/home/cua/grow/target.txt", b"12345678901".to_vec());
    proxy.hold_replies(false);
    let response = task.await.expect("task");
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
}
