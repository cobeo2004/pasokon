use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon_core::Limits;
use serde_json::json;

use super::http;
use super::support::calls::{body, spawn_tool, tree, workspace};
use super::support::proxy::ReplyProxy;
use super::support::{Harness, assert_json, error_body, wait_until};

const TOO_LARGE: &str = "The file is too large.";
const TIMEOUT: &str = "The desktop did not answer in time.";

async fn wait_read_file(harness: &Harness, path: &str) {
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

async fn held(
    harness: &Harness,
    id: pasokon_core::SpaceId,
    proxy: &ReplyProxy,
    from: &str,
) -> tokio::task::JoinHandle<http::Response> {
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

async fn setup_held() -> (
    Harness,
    std::path::PathBuf,
    pasokon_core::SpaceId,
    ReplyProxy,
    tokio::task::JoinHandle<http::Response>,
) {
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
    let task = held(&harness, id, &proxy, "/home/cua/held.bin").await;
    wait_read_file(&harness, "/home/cua/held.bin").await;
    (harness, ws, id, proxy, task)
}

#[tokio::test]
async fn copy_out_empty_file_growing_past_limit_writes_nothing() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness
        .hub
        .set_limits(Limits {
            max_file_bytes: 10,
            ..Limits::default()
        })
        .expect("set limits");
    harness
        .mock
        .state
        .put_file("/home/cua/grow.bin", Vec::new());
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request(b"grow.bin");
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "fs_copy_out",
        body(
            &id.to_string(),
            "agent-a",
            json!({"from": "/home/cua/grow.bin", "to": "grown.bin"}),
        ),
    );
    wait_until(
        || async {
            (!harness
                .mock
                .state
                .observed
                .run_as_of("Stat", "/home/cua/grow.bin")
                .is_empty())
            .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    harness
        .mock
        .state
        .put_file("/home/cua/grow.bin", b"ten bytes!!".to_vec());
    proxy.hold_replies(false);
    let response = task.await.expect("task");
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
    assert_eq!(tree(&ws), Vec::<String>::new());
}

#[tokio::test]
async fn copy_out_held_download_cancelled_or_timed_out_leaves_nothing() {
    for mode in ["take", "pause", "close"] {
        let (harness, ws, id, _proxy, task) = setup_held().await;
        match mode {
            "take" => {
                let take = harness
                    .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
                    .await;
                assert_eq!(take.status, 200);
            }
            "pause" => {
                harness
                    .hub
                    .pause(id, false)
                    .await
                    .expect("pause starts")
                    .wait()
                    .await
                    .expect("pause finishes");
            }
            _ => harness.hub.close(Duration::from_secs(2)).await,
        }
        let response = task.await.expect("task");
        assert_eq!(response.status, 409);
        assert_eq!(tree(&ws), Vec::<String>::new());
    }

    let harness = super::support::start_with_all_timeouts(
        Duration::from_secs(15),
        Duration::from_secs(20),
        Duration::from_millis(200),
        Duration::from_secs(5),
    )
    .await;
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
    let task = held(&harness, id, &proxy, "/home/cua/held.bin").await;
    wait_read_file(&harness, "/home/cua/held.bin").await;
    let response = task.await.expect("task");
    assert_eq!(response.status, 500);
    assert_eq!(response.json(), error_body("backend_failed", TIMEOUT));
    assert_eq!(tree(&ws), Vec::<String>::new());
}
