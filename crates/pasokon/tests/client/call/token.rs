use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;

use super::super::daemon_file::{write_harness_info, write_info};
use super::super::harness;
use super::support::{REFUSED, check, client, closed_port, env, none};
use crate::support::{Prepared, Reply, error_response, header, ok_result};

#[tokio::test]
async fn stale_token_retries_once_with_the_file_token() {
    let server = Prepared::start(|index, _request| {
        if index == 0 {
            Reply::Bytes(error_response(401, "unauthorized", "Unauthorized."))
        } else {
            Reply::Bytes(ok_result(&json!({"spaces": []})))
        }
    })
    .await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(
        temp.path(),
        "agent-call",
        Some("0123456789abcdef"),
        env(&[("PASOKON_TOKEN", "stale-token")]),
    );
    let result = daemon
        .tool("space_list", json!({}), Duration::from_secs(5))
        .await
        .expect("tool result");
    assert_eq!(result, json!({"spaces": []}));
    assert_eq!(server.count(), 2, "one refused call and one retried call");
    let requests = server.requests();
    assert_eq!(
        header(&requests[0], "authorization").as_deref(),
        Some("Bearer stale-token")
    );
    assert_eq!(
        header(&requests[1], "authorization").as_deref(),
        Some("Bearer file-token")
    );
}

#[tokio::test]
async fn a_stale_token_runs_the_real_tool_only_once() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let temp = TempDir::new().expect("temp dir");
    write_harness_info(&harness, temp.path());
    let daemon = client(
        temp.path(),
        "agent-once",
        Some(&id.to_string()),
        env(&[("PASOKON_TOKEN", "stale-token")]),
    );
    let result = daemon
        .tool(
            "click",
            json!({"x": 100.0, "y": 200.0}),
            Duration::from_secs(5),
        )
        .await
        .expect("click");
    assert_eq!(result, json!({}));
    let clicks = harness
        .observed_pointer()
        .into_iter()
        .filter(|item| item.contains("Click("))
        .count();
    assert_eq!(clicks, 1, "the tool must run once after the 401 retry");
}

#[tokio::test]
async fn two_401s_return_the_refused_error_after_one_retry() {
    let server =
        Prepared::start(|_, _| Reply::Bytes(error_response(401, "unauthorized", "Unauthorized.")))
            .await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-call", None, none());
    let error = daemon
        .tool("space_list", json!({}), Duration::from_secs(5))
        .await
        .expect_err("refused twice");
    check(&error, "backend_failed", REFUSED);
    assert_eq!(server.count(), 2);
    let debug = format!("{error:?}");
    assert!(!debug.contains("file-token"), "{debug}");
}

#[tokio::test]
async fn a_daemon_restarted_on_a_new_port_uses_the_new_file_token() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"ok": true})))).await;
    let temp = TempDir::new().expect("temp dir");
    let old_port = closed_port();
    write_info(temp.path(), old_port, std::process::id(), "old-token");
    let dir = temp.path().to_path_buf();
    let port = server.port;
    let daemon = client(temp.path(), "agent-call", None, move |name: &str| {
        if name == "PASOKON_TOKEN" {
            write_info(&dir, port, std::process::id(), "new-token");
            return Some("stale-env-token".to_string());
        }
        None
    });
    let result = daemon
        .tool("space_list", json!({}), Duration::from_secs(5))
        .await
        .expect("retry after restart");
    assert_eq!(result, json!({"ok": true}));
    assert_eq!(server.count(), 1);
    let requests = server.requests();
    assert_eq!(
        header(&requests[0], "authorization").as_deref(),
        Some("Bearer new-token")
    );
}
