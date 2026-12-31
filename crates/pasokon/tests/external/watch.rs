use std::time::{Duration, Instant};

use serde_json::json;
use tokio::task::JoinHandle;

use crate::http;
use crate::support::{Harness, Page};

fn spawn_watch(h: &Harness, sid: &str) -> JoinHandle<http::Response> {
    let port = h.port();
    let host = h.host();
    let target = format!("/x/{sid}/watch");
    tokio::spawn(async move {
        http::request(port, "GET", &target, &[("Host".to_string(), host)], b"").await
    })
}

async fn established_watch(h: &Harness, sid: &str) -> JoinHandle<http::Response> {
    let watch = spawn_watch(h, sid);
    tokio::time::sleep(Duration::from_millis(100)).await;
    watch
}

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

async fn assert_cut_answers_200(watch: JoinHandle<http::Response>) {
    let response = tokio::time::timeout(Duration::from_secs(1), watch)
        .await
        .expect("watch answers within 1 s")
        .expect("watch task");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_watch_headers(&response);
}

async fn decline_agent_request(h: &Harness) -> Page {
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
    let watch = established_watch(h, &page.sid).await;
    let response = h.hand_back(h.id, epoch).await;
    assert_eq!(response.status, 200, "{}", response.text());
    assert_cut_answers_200(watch).await;
    page
}

#[tokio::test]
async fn a_watch_stays_open_while_the_session_lives_and_answers_204_after_the_time() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let watch = spawn_watch(&h, &page.sid);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        !watch.is_finished(),
        "watch answered while the session was still live"
    );
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(24)).await;
    assert!(
        !watch.is_finished(),
        "watch answered before twenty-five seconds"
    );
    tokio::time::advance(Duration::from_secs(1)).await;
    tokio::time::resume();
    let response = tokio::time::timeout(Duration::from_secs(1), watch)
        .await
        .expect("watch answers 204 after the time")
        .expect("watch task");
    assert_eq!(response.status, 204, "body: {}", response.text());
    assert_watch_headers(&response);

    let again = spawn_watch(&h, &page.sid);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!again.is_finished(), "second watch answered too soon");
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(25)).await;
    tokio::time::resume();
    let response = tokio::time::timeout(Duration::from_secs(1), again)
        .await
        .expect("second watch answers 204 after the time")
        .expect("watch task");
    assert_eq!(response.status, 204, "body: {}", response.text());
    assert_watch_headers(&response);
}

#[tokio::test]
async fn a_watch_answers_200_after_hand_back() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let watch = established_watch(&h, &page.sid).await;
    let response = h.hand_back(h.id, epoch).await;
    assert_eq!(response.status, 200, "{}", response.text());
    assert_cut_answers_200(watch).await;
}

#[tokio::test]
async fn a_watch_answers_200_after_a_declined_request() {
    let h = Harness::start().await;
    let _page = decline_agent_request(&h).await;
}

#[tokio::test]
async fn a_watch_answers_200_after_pause() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let watch = established_watch(&h, &page.sid).await;
    let pause = h.hub.pause(h.id, true).await.expect("pause starts");
    assert_cut_answers_200(watch).await;
    pause.wait().await.expect("pause finishes");
}

#[tokio::test]
async fn a_watch_answers_200_after_stop() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let watch = established_watch(&h, &page.sid).await;
    let stop = h.hub.stop(h.id).await.expect("stop starts");
    assert_cut_answers_200(watch).await;
    stop.wait().await.expect("stop finishes");
}

#[tokio::test]
async fn a_watch_answers_200_after_delete() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let watch = established_watch(&h, &page.sid).await;
    let delete = h.hub.delete(h.id).await.expect("delete starts");
    assert_cut_answers_200(watch).await;
    delete.wait().await.expect("delete finishes");
}

#[tokio::test]
async fn a_watch_answers_200_after_the_server_stops() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let watch = established_watch(&h, &page.sid).await;
    h.server.stop();
    assert_cut_answers_200(watch).await;
}

#[tokio::test]
async fn a_watch_answers_200_when_the_ninth_page_pushes_it_out() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let watch = established_watch(&h, &page.sid).await;
    for _ in 0..8 {
        h.open_page_for().await;
    }
    assert_cut_answers_200(watch).await;
}

#[tokio::test]
async fn an_open_watch_does_not_delay_hand_back() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let watch = established_watch(&h, &page.sid).await;
    let started = Instant::now();
    let response = h.hand_back(h.id, epoch).await;
    let elapsed = started.elapsed();
    assert_eq!(response.status, 200, "{}", response.text());
    assert!(
        elapsed < Duration::from_millis(500),
        "hand back with an open watch took {elapsed:?}"
    );
    assert_cut_answers_200(watch).await;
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
