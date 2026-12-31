use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use serde_json::json;

use super::support::calls::{body, spawn_tool, workspace};
use super::support::proxy::ReplyProxy;
use super::support::{assert_json, error_body, wait_until};

const FAILED: &str = "The desktop could not do that.";

fn report_count(harness: &super::support::Harness) -> (u64, u64) {
    let observed = &harness.mock.state.observed;
    (
        observed
            .write_file_streams
            .load(std::sync::atomic::Ordering::Relaxed),
        observed
            .upload_chunks
            .load(std::sync::atomic::Ordering::Relaxed),
    )
}

#[tokio::test]
async fn fs_write_lost_reply_is_backend_failed_and_uploaded_once() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .mock
        .state
        .put_file("/home/cua/file.txt", b"old".to_vec());
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request(b"/home/cua/file.txt");
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "fs_write",
        body(
            &id.to_string(),
            "agent-a",
            json!({"path": "/home/cua/file.txt", "content": "new"}),
        ),
    );
    wait_until(
        || async {
            (harness.mock.state.file("/home/cua/file.txt") == Some(b"new".to_vec())).then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    assert!(!task.is_finished(), "the upload reply is held");
    harness
        .mock
        .state
        .put_file("/home/cua/file.txt", b"edited on the desktop".to_vec());
    proxy.drop_next_reply();
    proxy.hold_replies(false);
    let response = task.await.expect("task");
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
    assert_eq!(
        harness.mock.state.file("/home/cua/file.txt"),
        Some(b"edited on the desktop".to_vec())
    );
    assert_eq!(report_count(&harness), (1, 0));
}

#[tokio::test]
async fn fs_copy_in_lost_reply_is_backend_failed_and_uploaded_once() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    std::fs::write(ws.join("in.txt"), b"new").expect("host file");
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request(b"/home/cua/copied.txt");
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "fs_copy_in",
        body(
            &id.to_string(),
            "agent-a",
            json!({"from": "in.txt", "to": "/home/cua/copied.txt"}),
        ),
    );
    wait_until(
        || async {
            (harness.mock.state.file("/home/cua/copied.txt") == Some(b"new".to_vec())).then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    assert!(!task.is_finished(), "the upload reply is held");
    harness
        .mock
        .state
        .put_file("/home/cua/copied.txt", b"edited on the desktop".to_vec());
    proxy.drop_next_reply();
    proxy.hold_replies(false);
    let response = task.await.expect("task");
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
    assert_eq!(
        harness.mock.state.file("/home/cua/copied.txt"),
        Some(b"edited on the desktop".to_vec())
    );
    assert_eq!(report_count(&harness), (1, 0));
}
