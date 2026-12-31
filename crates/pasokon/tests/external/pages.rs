use crate::http;
use crate::support::{self, pages};

const OUR_INDEX: &str = include_str!("../../src/daemon/server/external/page/index.html");
const OUR_SCRIPT: &str = include_str!("../../src/daemon/server/external/page/pasokon.js");

fn expected_csp(port: u16) -> String {
    format!(
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self' blob:; worker-src 'self' blob:; connect-src 'self' ws://127.0.0.1:{port}; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    )
}

fn expected_content_type(name: &str) -> Option<&'static str> {
    match name {
        "" | "index.html" => Some("text/html; charset=utf-8"),
        "pasokon.js" => Some("text/javascript; charset=utf-8"),
        _ => pages::content_type(name),
    }
}

fn assert_page_headers(response: &http::Response, name: &str, port: u16) {
    assert_eq!(response.status, 200, "{name}");
    assert_eq!(
        response.header("content-type"),
        expected_content_type(name),
        "{name}"
    );
    assert_eq!(response.header("cache-control"), Some("no-store"), "{name}");
    assert_eq!(
        response.header("referrer-policy"),
        Some("no-referrer"),
        "{name}"
    );
    assert_eq!(
        response.header("x-content-type-options"),
        Some("nosniff"),
        "{name}"
    );
    assert_eq!(
        response.header("cross-origin-opener-policy"),
        Some("same-origin"),
        "{name}"
    );
    assert_eq!(
        response.header("permissions-policy"),
        Some(
            "microphone=(), camera=(), clipboard-read=(), clipboard-write=(), fullscreen=(self), keyboard-map=(self)"
        ),
        "{name}"
    );
    assert_eq!(
        response.header("content-security-policy"),
        Some(expected_csp(port).as_str()),
        "{name}"
    );
}

#[tokio::test]
async fn our_index_and_script_and_the_four_cua_files_have_their_headers() {
    let h = support::Harness::start().await;
    let page = h.open_page_for().await;
    for name in [
        "index.css",
        "viewer.js",
        "audioWorklet.js",
        "captureWorklet.js",
    ] {
        let response = h.page_get(&page, name).await;
        assert_page_headers(&response, name, h.port());
        assert_eq!(response.body, pages::file(name).unwrap(), "{name}");
    }
    let index = h.page_get(&page, "index.html").await;
    assert_page_headers(&index, "index.html", h.port());
    assert_eq!(index.body, OUR_INDEX.as_bytes());
    assert_ne!(index.body, pages::file("index.html").unwrap());

    let script = h.page_get(&page, "pasokon.js").await;
    assert_page_headers(&script, "pasokon.js", h.port());
    assert_eq!(script.body, OUR_SCRIPT.as_bytes());

    let bare = h.page_get(&page, "").await;
    assert_page_headers(&bare, "index.html", h.port());
    assert_eq!(bare.body, OUR_INDEX.as_bytes());

    for name in [
        "other.html",
        "index.htm",
        "..",
        "%2e%2e",
        "%2E%2E",
        "a/b",
        "viewer.js/extra",
        "index.html%00",
        "pasokon.js/extra",
    ] {
        let target = format!("/x/{}/viewer/{}", page.sid, name);
        let response = http::request(
            h.port(),
            "GET",
            &target,
            &[("Host".to_string(), h.host())],
            b"",
        )
        .await;
        assert_eq!(response.status, 404, "{name}: {}", response.text());
    }
    let subfolder = format!("/x/{}/viewer/a/b", page.sid);
    let response = http::request(
        h.port(),
        "GET",
        &subfolder,
        &[("Host".to_string(), h.host())],
        b"",
    )
    .await;
    assert_eq!(response.status, 404);
}

#[tokio::test]
async fn the_five_files_are_fetched_once_per_daemon() {
    let h = support::Harness::start().await;
    let first = h.open_page_for().await;
    let second = h.open_page_for().await;
    assert_eq!(h.page_get(&first, "index.html").await.status, 200);
    assert_eq!(h.page_get(&second, "index.html").await.status, 200);
    let fetches = h
        .state()
        .requests()
        .into_iter()
        .filter(|request| request.method == "GET" && request.target.starts_with("/viewer/"))
        .map(|request| request.target)
        .collect::<Vec<_>>();
    assert_eq!(fetches.len(), 5);
    for name in pages::NAMES {
        assert!(
            fetches
                .iter()
                .any(|target| target == &format!("/viewer/{name}")),
            "{name} was not fetched"
        );
    }
}

#[tokio::test]
async fn a_normal_server_refuses_our_own_files_with_the_502_page() {
    let h = support::Harness::start_normal().await;
    let (url, _) = h.link(h.id).await;
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let response = h.open_link(path).await;
    assert_eq!(response.status, 502, "{}", response.text());
    assert!(
        response
            .text()
            .contains("This computer's viewer page is not the one pasokon knows."),
        "{}",
        response.text()
    );
    assert_eq!(response.header("cache-control"), Some("no-store"));
}

#[tokio::test]
async fn a_changed_file_answers_502_and_the_next_open_tries_again() {
    let h = support::Harness::start().await;
    h.state()
        .override_page("index.css", b"not the pinned stylesheet".to_vec());
    let (url, _) = h.link(h.id).await;
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let response = h.open_link(path).await;
    assert_eq!(response.status, 502, "{}", response.text());
    assert!(
        response
            .text()
            .contains("This computer's viewer page is not the one pasokon knows."),
        "{}",
        response.text()
    );
    assert_eq!(
        response.header("content-security-policy"),
        Some("default-src 'none'; style-src 'unsafe-inline'")
    );
    assert_eq!(response.header("cache-control"), Some("no-store"));

    h.state().clear_page_override("index.css");
    let (url, _) = h.link(h.id).await;
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let response = h.open_link(path).await;
    assert_eq!(response.status, 303, "{}", response.text());
    let page = support::page_from_location(response.header("location").unwrap());
    let css = h.page_get(&page, "index.css").await;
    assert_page_headers(&css, "index.css", h.port());
    assert_eq!(css.body, pages::file("index.css").unwrap());
}

#[tokio::test]
async fn a_changed_cua_index_answers_502_and_the_next_open_tries_again() {
    let h = support::Harness::start().await;
    h.state()
        .override_page("index.html", b"not Cua's index".to_vec());
    let (url, _) = h.link(h.id).await;
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let response = h.open_link(path).await;
    assert_eq!(response.status, 502, "{}", response.text());
    assert!(
        response
            .text()
            .contains("This computer's viewer page is not the one pasokon knows."),
        "{}",
        response.text()
    );
    assert_eq!(
        response.header("content-security-policy"),
        Some("default-src 'none'; style-src 'unsafe-inline'")
    );

    h.state().clear_page_override("index.html");
    let (url, _) = h.link(h.id).await;
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let response = h.open_link(path).await;
    assert_eq!(response.status, 303, "{}", response.text());
    let page = support::page_from_location(response.header("location").unwrap());
    let index = h.page_get(&page, "index.html").await;
    assert_page_headers(&index, "index.html", h.port());
    assert_eq!(index.body, OUR_INDEX.as_bytes());
}
