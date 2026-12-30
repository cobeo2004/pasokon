use super::http::{self, Response};
use super::support::{assert_json, error_body};

fn with_headers(mut base: Vec<(String, String)>, extra: &[(&str, &str)]) -> Vec<(String, String)> {
    for (name, value) in extra {
        base.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
        base.push((name.to_string(), value.to_string()));
    }
    base
}

#[tokio::test]
async fn wrong_missing_and_extra_host_are_forbidden() {
    let harness = super::support::start().await;
    let port = harness.port();
    let body = r#"{"maxRunning":4}"#;
    let auth = format!("Bearer {}", harness.server.operator_token());

    for host in [
        format!("127.0.0.1:{}", port.saturating_add(1)),
        format!("localhost:{port}"),
        format!("127.0.0.1:{port}.extra"),
        format!("127.0.0.1:{port}:80"),
        "example.test".to_string(),
    ] {
        let headers = vec![
            ("Host".to_string(), host),
            ("Authorization".to_string(), auth.clone()),
        ];
        let response = http::request(
            port,
            "PUT",
            "/v1/operator/settings",
            &headers,
            body.as_bytes(),
        )
        .await;
        assert_json(&response, 403, &error_body("forbidden", "Forbidden."));
    }

    let raw = format!("GET /v1/operator/snapshot HTTP/1.0\r\nAuthorization: {auth}\r\n\r\n");
    let response = http::send_bytes(port, raw.as_bytes()).await;
    assert_json(&response, 403, &error_body("forbidden", "Forbidden."));

    let raw = format!(
        "PUT /v1/operator/settings HTTP/1.0\r\nAuthorization: {auth}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let response = http::send_bytes(port, raw.as_bytes()).await;
    assert_json(&response, 403, &error_body("forbidden", "Forbidden."));

    let snapshot = harness.hub.snapshot();
    assert_eq!(snapshot.max_running, 5);
}

#[tokio::test]
async fn extra_host_headers_are_forbidden() {
    let harness = super::support::start().await;
    let port = harness.port();
    let auth = format!("Bearer {}", harness.server.operator_token());
    let raw = format!(
        "PUT /v1/operator/settings HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Length: 17\r\n\r\n{{\"maxRunning\":4}}"
    );
    let response = http::send_bytes(port, raw.as_bytes()).await;
    if response.status == 403 {
        assert_json(&response, 403, &error_body("forbidden", "Forbidden."));
    } else {
        assert!(
            response.status == 400 || response.status == 403,
            "duplicate Host must be refused, got {}",
            response.status
        );
    }
    assert_eq!(harness.hub.snapshot().max_running, 5);
}

#[tokio::test]
async fn missing_host_with_http11_reaches_guard_or_is_refused() {
    let harness = super::support::start().await;
    let port = harness.port();
    let auth = format!("Bearer {}", harness.server.operator_token());
    let raw = format!(
        "PUT /v1/operator/settings HTTP/1.1\r\nAuthorization: {auth}\r\nContent-Length: 17\r\n\r\n{{\"maxRunning\":4}}"
    );
    let response = http::send_bytes(port, raw.as_bytes()).await;
    assert_eq!(response.status, 403);
    assert_json(&response, 403, &error_body("forbidden", "Forbidden."));
}

#[tokio::test]
async fn any_origin_is_forbidden() {
    let harness = super::support::start().await;
    let port = harness.port();
    let base = harness.op_headers();
    for origin in [
        "http://localhost:3000",
        "null",
        "http://127.0.0.1",
        "file://",
    ] {
        let headers = with_headers(base.clone(), &[("Origin", origin)]);
        let response = http::request(
            port,
            "PUT",
            "/v1/operator/settings",
            &headers,
            br#"{"maxRunning":4}"#,
        )
        .await;
        assert_json(&response, 403, &error_body("forbidden", "Forbidden."));
    }
    assert_eq!(harness.hub.snapshot().max_running, 5);
}

#[tokio::test]
async fn missing_wrong_and_other_group_tokens_are_unauthorized() {
    let harness = super::support::start().await;
    let port = harness.port();
    let operator = harness.server.operator_token().to_string();
    let agent = harness.server.agent_token().to_string();
    let host = format!("127.0.0.1:{port}");

    for target in ["/v1/operator/snapshot", "/v1/agent/info"] {
        let missing = vec![("Host".to_string(), host.clone())];
        let response = http::request(port, "GET", target, &missing, b"").await;
        assert_json(&response, 401, &error_body("unauthorized", "Unauthorized."));

        for token in [
            "",
            "wrong",
            "Bearer",
            "Bearer wrong",
            &format!("{operator}x"),
        ] {
            let headers = vec![
                ("Host".to_string(), host.clone()),
                ("Authorization".to_string(), format!("Bearer {token}")),
            ];
            let response = http::request(port, "GET", target, &headers, b"").await;
            assert_json(&response, 401, &error_body("unauthorized", "Unauthorized."));
        }

        let bare = vec![
            ("Host".to_string(), host.clone()),
            ("Authorization".to_string(), "Bearer".to_string()),
        ];
        let response = http::request(port, "GET", target, &bare, b"").await;
        assert_json(&response, 401, &error_body("unauthorized", "Unauthorized."));
    }

    let wrong_group = vec![
        ("Host".to_string(), host.clone()),
        ("Authorization".to_string(), format!("Bearer {agent}")),
    ];
    let response = http::request(port, "GET", "/v1/operator/snapshot", &wrong_group, b"").await;
    assert_json(&response, 401, &error_body("unauthorized", "Unauthorized."));

    let other_group = vec![
        ("Host".to_string(), host.clone()),
        ("Authorization".to_string(), format!("Bearer {operator}")),
    ];
    let response = http::request(port, "GET", "/v1/agent/info", &other_group, b"").await;
    assert_json(&response, 401, &error_body("unauthorized", "Unauthorized."));

    let response = http::request(
        port,
        "GET",
        "/v1/operator/snapshot",
        &harness.op_headers(),
        b"",
    )
    .await;
    assert_eq!(response.status, 200);

    let response =
        http::request(port, "GET", "/v1/agent/info", &harness.agent_headers(), b"").await;
    assert_eq!(response.status, 200);
}

#[tokio::test]
async fn refused_requests_never_change_the_hub() {
    let harness = super::support::start().await;
    let port = harness.port();
    let body = br#"{"maxRunning":4}"#;
    let wrong_host = vec![
        ("Host".to_string(), "localhost".to_string()),
        (
            "Authorization".to_string(),
            format!("Bearer {}", harness.server.operator_token()),
        ),
    ];
    let response = http::request(port, "PUT", "/v1/operator/settings", &wrong_host, body).await;
    assert_eq!(response.status, 403);

    let no_token = vec![("Host".to_string(), format!("127.0.0.1:{port}"))];
    let response = http::request(port, "PUT", "/v1/operator/settings", &no_token, body).await;
    assert_eq!(response.status, 401);

    let with_origin = with_headers(harness.op_headers(), &[("Origin", "http://evil.test")]);
    let response = http::request(port, "PUT", "/v1/operator/settings", &with_origin, body).await;
    assert_eq!(response.status, 403);

    let agent_on_operator = with_headers(
        harness.op_headers(),
        &[(
            "Authorization",
            &format!("Bearer {}", harness.server.agent_token()),
        )],
    );
    let response = http::request(
        port,
        "PUT",
        "/v1/operator/settings",
        &agent_on_operator,
        body,
    )
    .await;
    assert_eq!(response.status, 401);

    assert_eq!(harness.hub.snapshot().max_running, 5);
}

#[tokio::test]
async fn unknown_paths_are_empty_not_found_objects() {
    let harness = super::support::start().await;
    let port = harness.port();
    let host = format!("127.0.0.1:{port}");
    for (target, headers) in [
        ("/v1/operator/nope", harness.op_headers()),
        ("/v1/agent/nope", harness.agent_headers()),
        ("/v1/operator/nope", Vec::new()),
        ("/v1/agent/nope", Vec::new()),
        ("/nope", vec![("Host".to_string(), host.clone())]),
        ("/", vec![("Host".to_string(), host)]),
    ] {
        let response: Response = http::request(port, "GET", target, &headers, b"").await;
        assert_json(&response, 404, &serde_json::json!({}));
    }
    let wrong_method = http::request(
        port,
        "POST",
        "/v1/agent/info",
        &harness.agent_headers(),
        b"{}",
    )
    .await;
    assert_json(&wrong_method, 404, &serde_json::json!({}));
}
