use std::path::PathBuf;
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon_core::Limits;
use serde_json::json;

use super::http;
use super::support::proxy::ReplyProxy;
use super::support::{Harness, assert_json, error_body, wait_until};

const INVALID: &str = "The request is not valid.";
const ALREADY: &str = "There is already a file there.";

fn workspace(harness: &Harness, name: &str) -> PathBuf {
    let path = harness.dir.path().join(name);
    std::fs::create_dir_all(&path).expect("workspace dir");
    std::fs::canonicalize(&path).expect("canonical workspace")
}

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
async fn copy_out_grows_within_the_limit_and_never_replaces() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    set_limit(&harness, 100);
    harness
        .mock
        .state
        .put_file("/home/cua/grow.bin", b"12345".to_vec());
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    proxy.hold_after_request(b"grow.bin");
    let task = {
        let port = harness.port();
        let headers = harness.agent_headers();
        let body = json!({
            "space": {"id": id.to_string()},
            "agent": {"id": "agent-a", "label": "Agent A"},
            "args": {"from": "/home/cua/grow.bin", "to": "grown.bin"}
        })
        .to_string();
        tokio::spawn(async move {
            http::request(
                port,
                "POST",
                "/v1/agent/tools/fs_copy_out",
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
        .put_file("/home/cua/grow.bin", b"12345EXTRA".to_vec());
    proxy.hold_replies(false);
    let response = task.await.expect("task");
    assert_json(&response, 200, &json!({"result": {"size": 10}}));
    assert_eq!(
        std::fs::read(ws.join("grown.bin")).expect("grown"),
        b"12345EXTRA"
    );

    std::fs::write(ws.join("taken.bin"), b"old").expect("old");
    harness
        .mock
        .state
        .put_file("/home/cua/new.bin", b"new".to_vec());
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/new.bin", "to": "taken.bin"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", ALREADY));
    assert_eq!(
        std::fs::read(ws.join("taken.bin")).expect("old stays"),
        b"old"
    );

    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/new.bin", "to": "new/"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    std::fs::create_dir_all(ws.join("folder")).expect("folder");
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/new.bin", "to": "folder"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    harness
        .client
        .make_dir("/home/cua/desktop-folder")
        .await
        .expect("mkdir");
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/desktop-folder", "to": "f.txt"}),
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "That is a folder."),
    );
}

#[tokio::test]
async fn failed_copy_out_leaves_nothing_behind() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    let proxy = ReplyProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    harness
        .mock
        .state
        .put_file("/home/cua/vanish.bin", b"gone".to_vec());
    proxy.hold_after_request(b"vanish.bin");
    let task = {
        let port = harness.port();
        let headers = harness.agent_headers();
        let body = json!({
            "space": {"id": id.to_string()},
            "agent": {"id": "agent-a", "label": "Agent A"},
            "args": {"from": "/home/cua/vanish.bin", "to": "sub/out.bin"}
        })
        .to_string();
        tokio::spawn(async move {
            http::request(
                port,
                "POST",
                "/v1/agent/tools/fs_copy_out",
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
                .run_as_of("Stat", "/home/cua/vanish.bin")
                .is_empty())
            .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    harness
        .client
        .remove("/home/cua/vanish.bin", false)
        .await
        .expect("remove");
    proxy.hold_replies(false);
    let response = task.await.expect("task");
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "There is no such file or folder on the desktop.",
        ),
    );
    assert!(!ws.join("sub/out.bin").exists());
    let leftovers: Vec<_> = std::fs::read_dir(ws.join("sub"))
        .map(|entries| entries.flatten().map(|entry| entry.file_name()).collect())
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[tokio::test]
async fn copy_out_existing_target_downloads_nothing() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness
        .mock
        .state
        .put_file("/home/cua/source.bin", b"from desktop".to_vec());
    std::fs::write(ws.join("exists.bin"), b"old").expect("existing");
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/source.bin", "to": "exists.bin"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", ALREADY));
    assert!(
        harness
            .mock
            .state
            .observed
            .run_as_of("ReadFile", "/home/cua/source.bin")
            .is_empty(),
        "no download for an existing file"
    );
    assert_eq!(
        std::fs::read(ws.join("exists.bin")).expect("old stays"),
        b"old"
    );

    std::fs::create_dir_all(ws.join("folder")).expect("folder");
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/source.bin", "to": "folder"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    assert!(
        harness
            .mock
            .state
            .observed
            .run_as_of("ReadFile", "/home/cua/source.bin")
            .is_empty(),
        "no download for an existing folder"
    );
}
