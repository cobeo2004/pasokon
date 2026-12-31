use std::net::TcpListener;
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;

use super::support::{
    BAD_ANSWER, LOST, NOT_RUNNING, TIMED_OUT, check, client, closed_port, count_header, env, none,
};
use crate::daemon_file::write_info;
use crate::support::{
    Prepared, Reply, error_response, header, ok_result, request_json, request_line, response,
};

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
        response(200, b"not json"),
        response(200, b"[]"),
        response(200, br#"{"nope":1}"#),
        response(200, br#"{"error":{"code":"x","message":"y"}}"#),
        response(409, br#"{"nope":1}"#),
        response(409, br#"{"error":{"code":"x"}}"#),
        response(409, br#"{"error":{"code":1,"message":"y"}}"#),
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
        Reply::Bytes(error_response(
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
