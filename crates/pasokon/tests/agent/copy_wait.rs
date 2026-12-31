use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use serde_json::json;

use super::support::calls::{body, spawn_tool, tree, workspace};
use super::support::proxy::ReplyProxy;
use super::support::{assert_json, error_body, wait_until};

const OUTSIDE: &str = "That path is outside the workspace.";

fn refused(response: &super::http::Response) {
    assert_json(response, 403, &error_body("path_not_allowed", OUTSIDE));
}

async fn held_copy_out(
    harness: &super::support::Harness,
    id: pasokon_core::SpaceId,
    proxy: &ReplyProxy,
    from: &str,
) -> tokio::task::JoinHandle<super::http::Response> {
    let _ = proxy;
    spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "fs_copy_out",
        body(
            &id.to_string(),
            "agent-a",
            json!({"from": from, "to": "sub/out.bin"}),
        ),
    )
}

async fn wait_read_file(harness: &super::support::Harness, path: &str) {
    wait_until(
        || async {
            (!harness
                .mock
                .state
                .observed
                .run_as_of("ReadFile", path)
                .is_empty())
            .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
}

#[tokio::test]
async fn copies_wait_for_a_person_and_see_a_removed_workspace() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    std::fs::write(ws.join("in.bin"), b"host bytes").expect("host file");
    harness
        .mock
        .state
        .put_file("/home/cua/out.bin", b"desktop bytes".to_vec());
    let epoch = harness.hub.take(id).await.expect("take").epoch;
    let copy_in = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "fs_copy_in",
        body(
            &id.to_string(),
            "agent-a",
            json!({"from": "in.bin", "to": "/home/cua/from-in.bin"}),
        ),
    );
    let copy_out = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "fs_copy_out",
        body(
            &id.to_string(),
            "agent-a",
            json!({"from": "/home/cua/out.bin", "to": "sub/out.bin"}),
        ),
    );
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(!copy_in.is_finished());
    assert!(!copy_out.is_finished());
    assert_eq!(
        harness.hub.workspace_removed("ws-1").expect("remove"),
        Some(id)
    );
    harness.hub.hand_back(id, epoch, None).expect("hand back");
    let copy_in = copy_in.await.expect("copy in");
    let copy_out = copy_out.await.expect("copy out");
    refused(&copy_in);
    refused(&copy_out);
    assert_eq!(harness.mock.state.file("/home/cua/from-in.bin"), None);
    assert_eq!(
        harness
            .mock
            .state
            .observed
            .write_file_streams
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    assert_eq!(tree(&ws), vec!["in.bin".to_string()]);
}

#[tokio::test]
async fn copy_out_rechecks_the_workspace_after_a_held_download() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness
        .mock
        .state
        .put_file("/home/cua/held.bin", b"held bytes".to_vec());
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request_occurrence(b"held.bin", 2);
    let task = held_copy_out(&harness, id, &proxy, "/home/cua/held.bin").await;
    wait_read_file(&harness, "/home/cua/held.bin").await;
    assert_eq!(
        harness.hub.workspace_removed("ws-1").expect("remove"),
        Some(id)
    );
    proxy.hold_replies(false);
    let response = task.await.expect("task");
    refused(&response);
    assert_eq!(tree(&ws), Vec::<String>::new());
}

#[tokio::test]
async fn copy_out_caller_leaves_while_waiting_or_downloading() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness
        .mock
        .state
        .put_file("/home/cua/held.bin", b"held bytes".to_vec());
    let epoch = harness.hub.take(id).await.expect("take").epoch;
    let payload = body(
        &id.to_string(),
        "agent-a",
        json!({"from": "/home/cua/held.bin", "to": "sub/out.bin"}),
    );
    let bytes = super::http::encode(
        "POST",
        "/v1/agent/tools/fs_copy_out",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = super::http::open_and_send(harness.port(), &bytes).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(80)).await;
    harness.hub.hand_back(id, epoch, None).expect("hand back");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(tree(&ws), Vec::<String>::new());
    assert!(
        harness
            .mock
            .state
            .observed
            .fs_run_as
            .lock()
            .expect("lock")
            .is_empty(),
        "the gone caller never reached the desktop"
    );

    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness
        .mock
        .state
        .put_file("/home/cua/held.bin", b"held bytes".to_vec());
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request_occurrence(b"held.bin", 2);
    let payload = body(
        &id.to_string(),
        "agent-a",
        json!({"from": "/home/cua/held.bin", "to": "sub/out.bin"}),
    );
    let bytes = super::http::encode(
        "POST",
        "/v1/agent/tools/fs_copy_out",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = super::http::open_and_send(harness.port(), &bytes).await;
    wait_read_file(&harness, "/home/cua/held.bin").await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(80)).await;
    proxy.hold_replies(false);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(tree(&ws), Vec::<String>::new());
}
