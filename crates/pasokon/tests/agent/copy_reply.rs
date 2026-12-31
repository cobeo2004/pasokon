use cua_spacesd_client::SpacesdClient;
use serde_json::json;

use super::support::calls::workspace;
use super::support::proxy::ReplyProxy;
use super::support::{assert_json, error_body};

const FAILED: &str = "The desktop could not do that.";

fn report_count(harness: &super::support::Harness, path: &str) -> (u64, u64) {
    let _ = path;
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
    proxy.drop_next_reply();
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/file.txt", "content": "new"}),
        )
        .await;
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
    assert_eq!(
        harness.mock.state.file("/home/cua/file.txt"),
        Some(b"new".to_vec())
    );
    assert_eq!(report_count(&harness, "/home/cua/file.txt"), (1, 0));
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
    proxy.drop_next_reply();
    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "in.txt", "to": "/home/cua/copied.txt"}),
        )
        .await;
    assert_json(&response, 500, &error_body("backend_failed", FAILED));
    assert_eq!(
        harness.mock.state.file("/home/cua/copied.txt"),
        Some(b"new".to_vec())
    );
    assert_eq!(report_count(&harness, "/home/cua/copied.txt"), (1, 0));
}
