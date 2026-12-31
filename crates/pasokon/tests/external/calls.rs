use cua_spacesd_client::pb;

use crate::support::{
    self, OpenMode, close_media_body, empty_request_body, open_media_body, request_keyframe_body,
    set_preferences_body,
};

const OPEN: &str = "/cua.env.v1.StreamService/OpenMedia";
const CLOSE: &str = "/cua.env.v1.StreamService/CloseMedia";
const SET: &str = "/cua.env.v1.StreamService/SetPreferences";
const KEY: &str = "/cua.env.v1.StreamService/RequestKeyframe";

#[tokio::test]
async fn the_six_calls_pass_with_cua_ticket_and_the_page_key_never_goes_upstream() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    let cua_ticket = h.state().issued_tickets()[0].clone();
    let extra = [
        ("Accept", "application/grpc-web+proto"),
        ("x-grpc-web", "1"),
        ("x-user-agent", "test-agent"),
        ("grpc-timeout", "15S"),
        ("Cookie", "secret-cookie=1"),
        ("X-Custom", "must-not-cross"),
    ];
    let capabilities = h
        .call(
            &page,
            "/cua.env.v1.SystemService/GetCapabilities",
            &empty_request_body(),
            &extra,
        )
        .await;
    assert_eq!(capabilities.status, 200, "{}", capabilities.text());
    let targets = h
        .call(
            &page,
            "/cua.env.v1.StreamService/ListTargets",
            &empty_request_body(),
            &extra,
        )
        .await;
    assert_eq!(targets.status, 200, "{}", targets.text());
    let open = h
        .call(
            &page,
            OPEN,
            &open_media_body(pb::SessionPolicy::ViewOnly),
            &extra,
        )
        .await;
    assert_eq!(open.status, 200, "{}", open.text());
    let media = h.state().open_requests().last().unwrap().clone();
    let set = h
        .call(
            &page,
            SET,
            &set_preferences_body(&media.media_session_id),
            &extra,
        )
        .await;
    assert_eq!(set.status, 200, "{}", set.text());
    let key = h
        .call(
            &page,
            KEY,
            &request_keyframe_body(&media.media_session_id),
            &extra,
        )
        .await;
    assert_eq!(key.status, 200, "{}", key.text());
    let close = h
        .call(
            &page,
            CLOSE,
            &close_media_body(&media.media_session_id),
            &extra,
        )
        .await;
    assert_eq!(close.status, 200, "{}", close.text());
    assert_eq!(h.state().closes(), vec![media.media_session_id.clone()]);

    let upstream: Vec<_> = h
        .state()
        .requests()
        .into_iter()
        .filter(|request| request.method == "POST" && request.target.starts_with("/cua.env.v1."))
        .collect();
    let six: Vec<_> = upstream
        .iter()
        .filter(|request| {
            request.target == "/cua.env.v1.SystemService/GetCapabilities"
                || request.target == "/cua.env.v1.StreamService/ListTargets"
                || request.target == OPEN
                || request.target == SET
                || request.target == KEY
                || request.target == CLOSE
        })
        .collect();
    assert_eq!(six.len(), 6);
    let space_host = format!("127.0.0.1:{}", h.space.port);
    let expected_auth = format!("Bearer {cua_ticket}");
    for request in &six {
        assert_eq!(request.header("host"), Some(space_host.as_str()));
        assert_eq!(
            request.header_values("x-cua-env-authorization"),
            vec![expected_auth.as_str()]
        );
        assert!(request.header("cookie").is_none());
        assert!(request.header("origin").is_none());
        assert!(request.header("authorization").is_none());
        assert!(request.header("x-custom").is_none());
        assert_eq!(request.header("accept"), Some("application/grpc-web+proto"));
        assert_eq!(request.header("x-grpc-web"), Some("1"));
        assert_eq!(request.header("x-user-agent"), Some("test-agent"));
        assert_eq!(request.header("grpc-timeout"), Some("15S"));
        assert_eq!(
            request.header("content-type"),
            Some("application/grpc-web+proto")
        );
    }
    for request in h.state().requests() {
        assert!(!request.target.contains(&page.key));
        for (name, value) in &request.headers {
            assert!(
                !name.eq_ignore_ascii_case("x-cua-env-authorization") || !value.contains(&page.key)
            );
            assert!(!value.contains(&page.key));
        }
        assert!(
            !request
                .body
                .windows(page.key.len())
                .any(|w| w == page.key.as_bytes())
        );
    }
}

#[tokio::test]
async fn wrong_missing_and_double_keys_are_unauthorized() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    let target = format!("/x/{}/cua.env.v1.SystemService/GetCapabilities", page.sid);
    let body = empty_request_body();
    let base = vec![
        ("Host".to_string(), h.host()),
        ("Origin".to_string(), h.origin()),
    ];
    let cases: Vec<Vec<(String, String)>> = vec![
        base.clone(),
        with(&base, "x-cua-env-authorization", "Bearer wrong"),
        with(&base, "x-cua-env-authorization", "Bearer "),
        with(&base, "x-cua-env-authorization", "Bearer"),
        with(&base, "Authorization", &format!("Bearer {}", page.key)),
    ];
    for headers in cases {
        let response = crate::http::request(h.port(), "POST", &target, &headers, &body).await;
        assert_eq!(response.status, 401, "{}", response.text());
    }
    let mut double = with(
        &base,
        "x-cua-env-authorization",
        &format!("Bearer {}", page.key),
    );
    double.insert(
        0,
        (
            "x-cua-env-authorization".to_string(),
            format!("Bearer {}", page.key),
        ),
    );
    let response = crate::http::request(h.port(), "POST", &target, &double, &body).await;
    assert_eq!(response.status, 401, "{}", response.text());
}

fn with(base: &[(String, String)], name: &str, value: &str) -> Vec<(String, String)> {
    let mut out = base.to_vec();
    out.push((name.to_string(), value.to_string()));
    out
}

#[tokio::test]
async fn every_other_method_is_not_found_and_never_reaches_the_space() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    let before = h.state().requests().len();
    let forbidden = [
        "/cua.env.v1.SystemService/CreateViewerTicket",
        "/cua.env.v1.SystemService/Init",
        "/cua.env.v1.SystemService/Health",
        "/cua.env.v1.ComputerService/GetClipboard",
        "/cua.env.v1.ComputerService/SetClipboard",
        "/cua.env.v1.PresenceService/Join",
        "/cua.env.v1.ProcessService/StartProcess",
        "/cua.env.v1.StreamService/Unknown",
        "/cua.env.v1.StreamService/OpenMedia/extra",
        "/cua.env.v1.FilesystemService/ReadFile",
    ];
    for path in forbidden {
        let response = h.call(&page, path, &empty_request_body(), &[]).await;
        assert_eq!(response.status, 404, "{path}: {}", response.text());
    }
    let response = crate::http::request(
        h.port(),
        "GET",
        &format!("/x/{}/cua.env.v1.SystemService/GetCapabilities", page.sid),
        &[("Host".to_string(), h.host())],
        b"",
    )
    .await;
    assert_eq!(response.status, 404);
    assert_eq!(h.state().requests().len(), before);
}

#[tokio::test]
async fn answer_headers_are_filtered_and_status_is_kept() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    h.state().set_extra_headers(true);
    let response = h
        .call(
            &page,
            "/cua.env.v1.SystemService/GetCapabilities",
            &empty_request_body(),
            &[("Cookie", "secret=1")],
        )
        .await;
    assert_eq!(response.status, 200);
    assert_eq!(response.header("grpc-status"), Some("0"));
    assert_eq!(response.header("grpc-message"), Some("OK-MESSAGE"));
    assert!(response.header("set-cookie").is_none());
    assert!(response.header("x-extra").is_none());
    assert_eq!(response.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(response.header("referrer-policy"), Some("no-referrer"));
    assert_eq!(
        response.header("content-security-policy"),
        Some("default-src 'none'; sandbox")
    );
    assert_eq!(response.header("cache-control"), Some("no-store"));

    h.state().set_status_override(Some(503));
    let response = h
        .call(
            &page,
            "/cua.env.v1.SystemService/GetCapabilities",
            &empty_request_body(),
            &[],
        )
        .await;
    assert_eq!(response.status, 503);
    h.state().set_status_override(None);
    h.state().set_extra_headers(false);
}

#[tokio::test]
async fn bodies_over_the_limits_and_foreign_media_ids_are_refused() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    let before = h.state().requests().len();
    let too_big = vec![b'z'; 64 * 1024 + 1];
    let response = h
        .call(
            &page,
            "/cua.env.v1.SystemService/GetCapabilities",
            &too_big,
            &[],
        )
        .await;
    assert_eq!(response.status, 413);
    assert_eq!(h.state().requests().len(), before);

    h.state().set_open_mode(OpenMode::Oversized);
    let response = h
        .call(
            &page,
            OPEN,
            &open_media_body(pb::SessionPolicy::ViewOnly),
            &[],
        )
        .await;
    assert_eq!(response.status, 502);
    assert!(response.body.is_empty());
    h.state().set_open_mode(OpenMode::Ok);

    let other = h.open_page_for().await;
    let other_media = h.open_media(&other, pb::SessionPolicy::ViewOnly).await;
    let before = h.state().requests().len();
    for (path, body) in [
        (CLOSE, close_media_body(&other_media.media_session_id)),
        (SET, set_preferences_body(&other_media.media_session_id)),
        (KEY, request_keyframe_body(&other_media.media_session_id)),
    ] {
        let response = h.call(&page, path, &body, &[]).await;
        assert_eq!(response.status, 404, "{path}: {}", response.text());
    }
    let response = h
        .call(&page, CLOSE, &close_media_body("media-unknown"), &[])
        .await;
    assert_eq!(response.status, 404);
    assert_eq!(h.state().requests().len(), before);
}

#[tokio::test]
async fn a_seventeenth_media_session_closes_the_oldest() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    for _ in 0..17 {
        let _ = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    }
    let opens = h.state().open_requests();
    assert_eq!(opens.len(), 17);
    let first = opens[0].media_session_id.clone();
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        h.state()
            .wait(|state| state.closes().contains(&first).then_some(())),
    )
    .await
    .expect("oldest media session closed");
}
