use crate::http;
use crate::support::{self, assert_closed_page};

fn websocket_headers(h: &support::Harness, origin: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("Host".to_string(), h.host()),
        ("Connection".to_string(), "Upgrade".to_string()),
        ("Upgrade".to_string(), "websocket".to_string()),
        (
            "Sec-WebSocket-Key".to_string(),
            "dGhlIHNhbXBsZSBub25jZQ==".to_string(),
        ),
        ("Sec-WebSocket-Version".to_string(), "13".to_string()),
    ];
    if let Some(origin) = origin {
        headers.push(("Origin".to_string(), origin.to_string()));
    }
    headers
}

fn with(base: &[(String, String)], changes: &[(&str, Option<&str>)]) -> Vec<(String, String)> {
    let mut out = base.to_vec();
    for (name, value) in changes {
        out.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
        if let Some(value) = value {
            out.push((name.to_string(), value.to_string()));
        }
    }
    out
}

async fn status_of(
    h: &support::Harness,
    method: &str,
    target: &str,
    headers: &[(String, String)],
) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let bytes = http::encode(method, target, headers, b"");
    let mut stream = http::open_and_send(h.port(), &bytes).await;
    let _ = stream.shutdown().await;
    let mut raw = Vec::new();
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        stream.read_to_end(&mut raw),
    )
    .await;
    http::parse(&raw).status
}

type Kind = (&'static str, String, Vec<(String, String)>);

#[tokio::test]
async fn host_origin_and_fetch_site_are_checked_on_every_kind_of_address() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    let nonce_target = format!("/x/{}", "a".repeat(64));
    let page_target = format!("/x/{}/viewer/index.html", page.sid);
    let media_target = format!("/x/{}/media?ticket=x", page.sid);
    let call_target = format!("/x/{}/cua.env.v1.SystemService/GetCapabilities", page.sid);
    let kinds: [Kind; 4] = [
        (
            "GET",
            nonce_target.clone(),
            vec![("Host".to_string(), h.host())],
        ),
        (
            "GET",
            page_target.clone(),
            vec![("Host".to_string(), h.host())],
        ),
        (
            "GET",
            media_target.clone(),
            websocket_headers(&h, Some(&h.origin())),
        ),
        (
            "POST",
            call_target.clone(),
            vec![
                ("Host".to_string(), h.host()),
                ("Origin".to_string(), h.origin()),
            ],
        ),
    ];
    for (method, target, base) in &kinds {
        let method: &str = method;
        let target: &str = target;
        let wrong_hosts = [
            format!("127.0.0.1:{}", h.port().saturating_add(1)),
            format!("localhost:{}", h.port()),
            "127.0.0.1".to_string(),
        ];
        for host in wrong_hosts {
            let headers = with(base, &[("Host", Some(&host))]);
            assert_eq!(
                status_of(&h, method, target, &headers).await,
                403,
                "{method} {target} host {host}"
            );
        }
        if method == "GET" {
            let headers = with(base, &[("Origin", Some("http://127.0.0.1:1"))]);
            assert_eq!(status_of(&h, method, target, &headers).await, 403);
            let headers = with(base, &[("Origin", Some("null"))]);
            assert_eq!(status_of(&h, method, target, &headers).await, 403);
        }
        for (fetch, expected) in [
            ("cross-site", 403),
            ("same-site", 403),
            ("none", 0),
            ("same-origin", 0),
        ] {
            let mut headers = base.clone();
            headers.push(("Sec-Fetch-Site".to_string(), fetch.to_string()));
            let status = status_of(&h, method, target, &headers).await;
            if expected != 0 {
                assert_eq!(status, expected, "{method} {target} fetch {fetch}");
            } else if *target == page_target {
                assert_eq!(status, 200, "{method} {target} fetch {fetch}");
            } else if *target == call_target {
                assert_eq!(status, 401, "{method} {target} fetch {fetch}");
            } else {
                assert!(
                    status == 401 || status == 502,
                    "{method} {target} fetch {fetch}: {status}"
                );
            }
        }
    }
}

#[tokio::test]
async fn missing_origin_is_forbidden_on_post_and_websocket_but_not_get() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    let page_target = format!("/x/{}/viewer/index.html", page.sid);
    let headers = vec![("Host".to_string(), h.host())];
    assert_eq!(status_of(&h, "GET", &page_target, &headers).await, 200);

    let call_target = format!("/x/{}/cua.env.v1.SystemService/GetCapabilities", page.sid);
    let post_headers = vec![
        ("Host".to_string(), h.host()),
        (
            "x-cua-env-authorization".to_string(),
            format!("Bearer {}", page.key),
        ),
    ];
    assert_eq!(
        status_of(&h, "POST", &call_target, &post_headers).await,
        403
    );

    let media_target = format!("/x/{}/media?ticket=x", page.sid);
    let media = websocket_headers(&h, None);
    assert_eq!(status_of(&h, "GET", &media_target, &media).await, 403);
}

#[tokio::test]
async fn duplicate_host_is_forbidden() {
    let h = support::Harness::start().await;
    let raw = format!(
        "GET /x/{} HTTP/1.0\r\nHost: 127.0.0.1:{}\r\nHost: 127.0.0.1:{}\r\n\r\n",
        "a".repeat(64),
        h.port(),
        h.port()
    );
    let response = http::send_bytes(h.port(), raw.as_bytes()).await;
    assert_eq!(response.status, 403, "{}", response.text());
}

#[tokio::test]
async fn operator_and_agent_tokens_never_open_x_and_the_page_key_never_opens_v1() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    let operator = h.server.operator_token().to_string();
    let agent = h.server.agent_token().to_string();
    for token in [&operator, &agent] {
        let closed = h.open_link(&format!("/x/{token}")).await;
        assert_closed_page(&closed, 401);
        let call_target = format!("/x/{}/cua.env.v1.SystemService/GetCapabilities", page.sid);
        let headers = vec![
            ("Host".to_string(), h.host()),
            ("Origin".to_string(), h.origin()),
            (
                "x-cua-env-authorization".to_string(),
                format!("Bearer {token}"),
            ),
        ];
        let response = http::request(h.port(), "POST", &call_target, &headers, b"").await;
        assert_eq!(response.status, 401, "token must not open /x");
        let headers = vec![
            ("Host".to_string(), h.host()),
            ("Origin".to_string(), h.origin()),
            ("Authorization".to_string(), format!("Bearer {token}")),
        ];
        let response = http::request(h.port(), "POST", &call_target, &headers, b"").await;
        assert_eq!(response.status, 401, "Authorization must not open /x");
    }
    for target in ["/v1/operator/snapshot", "/v1/agent/info"] {
        let headers = vec![
            ("Host".to_string(), h.host()),
            ("Authorization".to_string(), format!("Bearer {}", page.key)),
        ];
        let response = http::request(h.port(), "GET", target, &headers, b"").await;
        assert_eq!(response.status, 401, "page key must not open {target}");
    }
}

#[tokio::test]
async fn a_nonce_and_a_sid_are_looked_up_only_in_their_own_set() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    let (url, _) = h.link(h.id).await;
    let nonce = url
        .strip_prefix(&format!("http://127.0.0.1:{}/x/", h.port()))
        .unwrap();
    let response = http::request(
        h.port(),
        "GET",
        &format!("/x/{nonce}/viewer/index.html"),
        &[("Host".to_string(), h.host())],
        b"",
    )
    .await;
    assert_closed_page(&response, 401);
    let response = h.open_link(&format!("/x/{}", page.sid)).await;
    assert_closed_page(&response, 401);
    let response = h.page_get(&page, "index.html").await;
    assert_eq!(response.status, 200, "the session must still be open");
}
