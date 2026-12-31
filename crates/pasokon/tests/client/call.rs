use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use pasokon::client::{Agent, ClientError, DaemonClient, Space};
use serde_json::json;
use tempfile::TempDir;

use super::daemon_file::{write_harness_info, write_info};
use super::harness;
use super::support::{self, Prepared, Reply, header, ok_result, request_json, request_line};
use super::wait::wait_until;

const LOST: &str = "The service stopped before it answered. The action may have happened.";
const TIMED_OUT: &str = "The service did not answer in time. The action may have happened.";
const REFUSED: &str = "The service refused this command. Try again.";
const BAD_ANSWER: &str = "The service gave an answer pasokon does not understand.";
const NOT_RUNNING: &str =
    "The pasokon service is not running. Open Orca with the pasokon plugin on.";

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + Send + Sync + 'static {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    move |name: &str| map.get(name).cloned()
}

fn none() -> impl Fn(&str) -> Option<String> + Send + Sync + 'static {
    |_| None
}

fn client(
    dir: &std::path::Path,
    id: &str,
    space_id: Option<&str>,
    lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
) -> DaemonClient {
    DaemonClient::with_data_dir(
        Agent {
            id: id.to_string(),
            label: "Agent".to_string(),
        },
        Space {
            id: space_id.map(str::to_string),
            env: None,
            cwd: None,
        },
        lookup,
        dir.to_path_buf(),
    )
}

fn closed_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    port
}

fn check(error: &ClientError, code: &str, message: &str) {
    assert_eq!(error.code, code);
    assert_eq!(error.message, message);
}

fn count_header(request: &[u8], name: &str) -> usize {
    let end = support::find(request, b"\r\n\r\n").expect("head end");
    let head = String::from_utf8_lossy(&request[..end]);
    head.lines()
        .skip(1)
        .filter(|line| {
            line.split_once(':')
                .is_some_and(|(key, _)| key.eq_ignore_ascii_case(name))
        })
        .count()
}

#[tokio::test]
async fn stale_token_retries_once_with_the_file_token() {
    let server = Prepared::start(|index, _request| {
        if index == 0 {
            Reply::Bytes(support::error_response(
                401,
                "unauthorized",
                "Unauthorized.",
            ))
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
    let server = Prepared::start(|_, _| {
        Reply::Bytes(support::error_response(
            401,
            "unauthorized",
            "Unauthorized.",
        ))
    })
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
async fn a_daemon_restarted_on_a_new_port_is_tried_once_more() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"ok": true})))).await;
    let temp = TempDir::new().expect("temp dir");
    let old_port = closed_port();
    write_info(temp.path(), old_port, std::process::id(), "old-token");
    let dir = temp.path().to_path_buf();
    let port = server.port;
    let daemon = client(temp.path(), "agent-call", None, move |name: &str| {
        if name == "PASOKON_TOKEN" {
            write_info(&dir, port, std::process::id(), "new-token");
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

#[tokio::test]
async fn nobody_on_the_port_is_daemon_not_running() {
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), closed_port(), std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-call", None, none());
    let error = daemon
        .tool("space_list", json!({}), Duration::from_secs(5))
        .await
        .expect_err("nobody listening");
    check(&error, "daemon_not_running", NOT_RUNNING);
}

#[tokio::test]
async fn a_cut_connection_after_the_request_is_not_sent_again() {
    let server = Prepared::start(|_, _| Reply::Cut).await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-call", None, none());
    let error = daemon
        .tool("click", json!({"x": 1.0, "y": 2.0}), Duration::from_secs(5))
        .await
        .expect_err("cut");
    check(&error, "backend_failed", LOST);
    assert_eq!(server.count(), 1, "a lost call must not be sent twice");
    assert!(request_line(&server.requests()[0]).starts_with("POST "));
}

#[tokio::test]
async fn no_answer_in_time_is_timed_out() {
    let server = Prepared::start(|_, _| Reply::Hold).await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-call", None, none());
    let started = Instant::now();
    let error = daemon
        .tool(
            "click",
            json!({"x": 1.0, "y": 2.0}),
            Duration::from_millis(150),
        )
        .await
        .expect_err("timeout");
    check(&error, "backend_failed", TIMED_OUT);
    assert_eq!(server.count(), 1);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(started.elapsed() >= Duration::from_millis(100));
}

#[tokio::test]
async fn an_over_large_answer_is_refused() {
    let server = Prepared::start(|_, _| {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 33554433\r\nConnection: close\r\n\r\n";
        let mut bytes = head.as_bytes().to_vec();
        bytes.resize(head.len() + 33_554_433, b' ');
        Reply::Bytes(bytes)
    })
    .await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-call", None, none());
    let error = daemon
        .tool("space_list", json!({}), Duration::from_secs(5))
        .await
        .expect_err("too large");
    check(&error, "backend_failed", BAD_ANSWER);
    assert_eq!(server.count(), 1);
}

#[tokio::test]
async fn broken_json_and_wrong_shapes_are_bad_answers() {
    let bad_bodies: Vec<Vec<u8>> = vec![
        support::response(200, b"not json"),
        support::response(200, b"[]"),
        support::response(200, br#"{"nope":1}"#),
        support::response(200, br#"{"error":{"code":"x","message":"y"}}"#),
        support::response(409, br#"{"nope":1}"#),
        support::response(409, br#"{"error":{"code":"x"}}"#),
        support::response(409, br#"{"error":{"code":1,"message":"y"}}"#),
    ];
    for bytes in bad_bodies {
        let server = Prepared::start(move |_, _| Reply::Bytes(bytes.clone())).await;
        let temp = TempDir::new().expect("temp dir");
        write_info(temp.path(), server.port, std::process::id(), "file-token");
        let daemon = client(temp.path(), "agent-call", None, none());
        let error = daemon
            .tool("space_list", json!({}), Duration::from_secs(5))
            .await
            .expect_err("bad answer");
        check(&error, "backend_failed", BAD_ANSWER);
    }
}

#[tokio::test]
async fn daemon_error_code_and_message_arrive_unchanged() {
    let server = Prepared::start(|_, _| {
        Reply::Bytes(support::error_response(
            409,
            "space_busy",
            "Another agent is working with this Space.",
        ))
    })
    .await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-call", None, none());
    let error = daemon
        .tool("space_list", json!({}), Duration::from_secs(5))
        .await
        .expect_err("daemon error");
    check(
        &error,
        "space_busy",
        "Another agent is working with this Space.",
    );
}

#[tokio::test]
async fn proxy_variables_change_nothing() {
    let proxy = TcpListener::bind(("127.0.0.1", 0)).expect("proxy");
    proxy.set_nonblocking(true).expect("nonblocking");
    let proxy_port = proxy.local_addr().expect("proxy addr").port();
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"ok": true})))).await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let proxy_url = format!("http://127.0.0.1:{proxy_port}");
    let daemon = client(
        temp.path(),
        "agent-call",
        None,
        env(&[
            ("HTTP_PROXY", &proxy_url),
            ("ALL_PROXY", &proxy_url),
            ("http_proxy", &proxy_url),
            ("all_proxy", &proxy_url),
        ]),
    );
    let result = daemon
        .tool("space_list", json!({}), Duration::from_secs(5))
        .await
        .expect("direct call");
    assert_eq!(result, json!({"ok": true}));
    assert_eq!(server.count(), 1);
    assert!(proxy.accept().is_err(), "no proxy connection was made");
}

#[tokio::test]
async fn a_call_sends_one_host_one_bearer_and_no_origin() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"ok": true})))).await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-ident", Some("0123456789abcdef"), none());
    daemon
        .tool(
            "click",
            json!({"x": -1.5, "y": 2.0}),
            Duration::from_secs(5),
        )
        .await
        .expect("ok");
    let request = server.requests().remove(0);
    assert_eq!(
        request_line(&request),
        "POST /v1/agent/tools/click HTTP/1.1"
    );
    assert_eq!(count_header(&request, "host"), 1);
    assert_eq!(count_header(&request, "authorization"), 1);
    assert_eq!(count_header(&request, "content-type"), 1);
    assert_eq!(count_header(&request, "origin"), 0);
    assert_eq!(
        header(&request, "host").as_deref(),
        Some(format!("127.0.0.1:{}", server.port).as_str())
    );
    assert_eq!(
        header(&request, "authorization").as_deref(),
        Some("Bearer file-token")
    );
    assert_eq!(
        header(&request, "content-type").as_deref(),
        Some("application/json")
    );
    assert_eq!(
        request_json(&request),
        json!({
            "space": {"id": "0123456789abcdef"},
            "agent": {"id": "agent-ident", "label": "Agent"},
            "args": {"x": -1.5, "y": 2.0}
        })
    );
}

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
        Reply::Bytes(support::error_response(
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
