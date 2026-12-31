use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::pb;
use serde_json::json;
use tempfile::TempDir;

use super::super::daemon_file::{write_harness_info, write_info};
use super::super::harness;
use super::support::{client, env, none};
use crate::support::{Prepared, Reply, error_response};
use crate::wait::wait_until;

#[tokio::test]
async fn dropping_the_call_closes_the_socket_and_the_daemon_kills_the_command() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let temp = TempDir::new().expect("temp dir");
    write_harness_info(&harness, temp.path());
    let daemon = Arc::new(client(
        temp.path(),
        "agent-drop",
        Some(&id.to_string()),
        none(),
    ));
    let call = Arc::clone(&daemon);
    let task = tokio::spawn(async move {
        call.tool(
            "exec",
            json!({"command": "sleep 300000", "timeoutSeconds": 600}),
            Duration::from_secs(30),
        )
        .await
    });
    wait_until(
        || async {
            (harness.mock.state.last_pid().is_some()
                && !harness.mock.state.started_processes().is_empty())
            .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let pid = harness.mock.state.last_pid().expect("pid");
    task.abort();
    let _ = task.await;
    wait_until(
        || async {
            harness
                .mock
                .state
                .signals()
                .contains(&(pid, pb::Signal::Kill as i32, true))
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
}

#[tokio::test]
async fn debug_output_never_holds_the_token_or_secret_arguments() {
    let secret = "super-secret-text-and-reason";
    let server = Prepared::start(move |_, _| {
        Reply::Bytes(error_response(
            400,
            "invalid_input",
            "The request is not valid.",
        ))
    })
    .await;
    let temp = TempDir::new().expect("temp dir");
    write_info(
        temp.path(),
        server.port,
        std::process::id(),
        "token-in-file",
    );
    let daemon = client(
        temp.path(),
        "agent-call",
        None,
        env(&[("PASOKON_TOKEN", "token-in-env")]),
    );
    let error = daemon
        .tool("type_text", json!({"text": secret}), Duration::from_secs(5))
        .await
        .expect_err("refused");
    let debug = format!("{error:?}");
    assert!(!debug.contains(secret), "{debug}");
    assert!(!debug.contains("token-in-env"), "{debug}");
    assert!(!debug.contains("token-in-file"), "{debug}");
}
