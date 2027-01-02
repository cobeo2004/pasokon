use std::time::{Duration, Instant};

use serde_json::json;

use crate::http;
use crate::support::{Harness, Page};

fn assert_watch_headers(response: &http::Response) {
    assert_eq!(
        response.header("content-security-policy"),
        Some("default-src 'none'; sandbox")
    );
    assert_eq!(response.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(response.header("referrer-policy"), Some("no-referrer"));
    assert_eq!(response.header("cache-control"), Some("no-store"));
    assert!(response.body.is_empty(), "body: {}", response.text());
}

async fn assert_open(h: &Harness, page: &Page) {
    let started = Instant::now();
    let response = h.watch(&page.sid).await;
    assert_eq!(response.status, 204, "body: {}", response.text());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "a watch must never wait: the browser has six connections for all tabs"
    );
    assert_watch_headers(&response);
}

async fn assert_closed(h: &Harness, page: &Page) {
    let started = Instant::now();
    let mut response = h.watch(&page.sid).await;
    while response.status == 204 && started.elapsed() < Duration::from_secs(1) {
        tokio::time::sleep(Duration::from_millis(10)).await;
        response = h.watch(&page.sid).await;
    }
    assert_eq!(response.status, 401, "body: {}", response.text());
    assert!(response.body.is_empty());
    let index = h.page_get(page, "").await;
    assert_eq!(index.status, 401);
    assert!(index.text().contains("This viewer is closed."));
}

async fn decline_agent_request(h: &Harness) {
    let body = json!({
        "agent": {"id": "agent-a", "label": "Agent A"},
        "space": {"id": h.id.to_string()},
        "args": {"reason": "sign in"}
    });
    let asked = http::request(
        h.port(),
        "POST",
        "/v1/agent/tools/request_human_takeover",
        &h.agent_headers(),
        body.to_string().as_bytes(),
    )
    .await;
    assert_eq!(asked.status, 200, "{}", asked.text());
    let lease = h.snapshot_space(h.id).await["lease"].clone();
    let epoch = lease["epoch"].as_u64().expect("epoch");
    let page = h.open_page_for().await;
    assert!(page.view_only);
    assert_open(h, &page).await;
    let response = h.hand_back(h.id, epoch).await;
    assert_eq!(response.status, 200, "{}", response.text());
    assert_closed(h, &page).await;
}

#[tokio::test]
async fn a_watch_answers_at_once_while_the_session_lives() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    for _ in 0..3 {
        assert_open(&h, &page).await;
    }
}

#[tokio::test]
async fn a_watch_answers_401_after_hand_back() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    assert_open(&h, &page).await;
    let response = h.hand_back(h.id, epoch).await;
    assert_eq!(response.status, 200, "{}", response.text());
    assert_closed(&h, &page).await;
}

#[tokio::test]
async fn a_watch_answers_401_after_a_declined_request() {
    let h = Harness::start().await;
    decline_agent_request(&h).await;
}

#[tokio::test]
async fn a_watch_answers_401_after_pause() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    assert_open(&h, &page).await;
    let pause = h.hub.pause(h.id, true).await.expect("pause starts");
    assert_closed(&h, &page).await;
    pause.wait().await.expect("pause finishes");
}

#[tokio::test]
async fn a_watch_answers_401_after_stop() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    assert_open(&h, &page).await;
    let stop = h.hub.stop(h.id).await.expect("stop starts");
    assert_closed(&h, &page).await;
    stop.wait().await.expect("stop finishes");
}

#[tokio::test]
async fn a_watch_answers_401_after_delete() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    assert_open(&h, &page).await;
    let delete = h.hub.delete(h.id).await.expect("delete starts");
    assert_closed(&h, &page).await;
    delete.wait().await.expect("delete finishes");
}

#[tokio::test]
async fn a_watch_answers_401_when_the_ninth_page_pushes_it_out() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    assert_open(&h, &page).await;
    for _ in 0..8 {
        h.open_page_for().await;
    }
    assert_closed(&h, &page).await;
}

#[tokio::test]
async fn a_watch_refuses_unknown_and_closed_sessions_and_checks_its_requests() {
    let h = Harness::start().await;
    let unknown = h.open_link(&format!("/x/{}/watch", "b".repeat(64))).await;
    assert_eq!(unknown.status, 401);
    assert!(unknown.body.is_empty());

    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let closed_hand_back = h.hand_back(h.id, epoch).await;
    assert_eq!(closed_hand_back.status, 200, "{}", closed_hand_back.text());
    let closed = h.watch(&page.sid).await;
    assert_eq!(closed.status, 401);
    assert!(closed.body.is_empty());

    let live = h.open_page_for().await;
    let target = format!("/x/{}/watch", live.sid);
    let wrong_host = http::request(
        h.port(),
        "GET",
        &target,
        &[("Host".to_string(), "127.0.0.1:1".to_string())],
        b"",
    )
    .await;
    assert_eq!(wrong_host.status, 403);
    let foreign_origin = http::request(
        h.port(),
        "GET",
        &target,
        &[
            ("Host".to_string(), h.host()),
            ("Origin".to_string(), "http://evil.test".to_string()),
        ],
        b"",
    )
    .await;
    assert_eq!(foreign_origin.status, 403);
    let foreign_site = http::request(
        h.port(),
        "GET",
        &target,
        &[
            ("Host".to_string(), h.host()),
            ("Sec-Fetch-Site".to_string(), "cross-site".to_string()),
        ],
        b"",
    )
    .await;
    assert_eq!(foreign_site.status, 403);
    let post = http::request(
        h.port(),
        "POST",
        &target,
        &[
            ("Host".to_string(), h.host()),
            ("Origin".to_string(), h.origin()),
        ],
        b"",
    )
    .await;
    assert_eq!(post.status, 404);
}
