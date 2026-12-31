use serde_json::json;

use super::support::{assert_json, error_body};

const TOO_LARGE: &str = "The request is too large.";

fn tool_body() -> String {
    json!({"space": {}, "agent": {"id": "a", "label": "A"}, "args": {}}).to_string()
}

fn padded(base: &str, total: usize) -> Vec<u8> {
    let mut bytes = base.as_bytes().to_vec();
    if bytes.len() < total {
        bytes.resize(total, b' ');
    }
    bytes
}

#[tokio::test]
async fn tool_route_takes_six_mib_and_a_quarter_and_refuses_one_byte_more() {
    let harness = super::support::start().await;
    let base = tool_body();
    let limit = 6 * 1024 * 1024 + 256 * 1024;
    let body = padded(&base, limit);
    assert_eq!(body.len(), limit);
    let response = super::http::request(
        harness.port(),
        "POST",
        "/v1/agent/tools/space_list",
        &harness.agent_headers(),
        &body,
    )
    .await;
    assert_json(&response, 200, &json!({"result": {"spaces": []}}));

    let body = padded(&base, limit + 1);
    let response = super::support::calls::send_bytes(
        harness.port(),
        &super::http::encode(
            "POST",
            "/v1/agent/tools/space_list",
            &harness.agent_headers(),
            &body,
        ),
    )
    .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
}

#[tokio::test]
async fn escaped_one_mib_text_is_accepted() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let content = "\u{1}".repeat(1024 * 1024);
    let body = json!({
        "space": {"id": id.to_string()},
        "agent": {"id": "agent-a", "label": "Agent A"},
        "args": {"path": "/home/cua/escaped.txt", "content": content}
    })
    .to_string();
    assert!(body.len() > 6 * 1024 * 1024);
    assert!(body.len() < 6 * 1024 * 1024 + 256 * 1024);
    let response = super::http::request(
        harness.port(),
        "POST",
        "/v1/agent/tools/fs_write",
        &harness.agent_headers(),
        body.as_bytes(),
    )
    .await;
    assert_json(&response, 200, &json!({"result": {"size": 1024 * 1024}}));
    assert_eq!(
        harness
            .mock
            .state
            .file("/home/cua/escaped.txt")
            .map(|bytes| bytes.len()),
        Some(1024 * 1024)
    );
}

#[tokio::test]
async fn other_routes_stay_at_256_kib() {
    let harness = super::support::start().await;
    let body = padded("{}", 256 * 1024);
    let response = harness
        .op(
            "PUT",
            "/v1/operator/settings",
            &String::from_utf8(body).expect("utf8"),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());

    let body = padded("{}", 256 * 1024 + 1);
    let response = harness
        .op(
            "PUT",
            "/v1/operator/settings",
            &String::from_utf8(body).expect("utf8"),
        )
        .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
}

#[tokio::test]
async fn wrong_key_is_refused_without_reading_the_body() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let harness = super::support::start().await;
    let port = harness.port();
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect server");
    let head = format!(
        "POST /v1/agent/tools/exec HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer wrong\r\nContent-Length: 20971520\r\n\r\n"
    );
    stream.write_all(head.as_bytes()).await.expect("send head");
    let mut buf = vec![0u8; 4096];
    let read = tokio::time::timeout(std::time::Duration::from_secs(1), stream.read(&mut buf))
        .await
        .expect("answers without the body")
        .expect("read response");
    let text = String::from_utf8_lossy(&buf[..read]).to_string();
    assert!(text.contains(" 401 "), "{text}");
    assert!(text.contains("Unauthorized."), "{text}");
    drop(stream);
}
