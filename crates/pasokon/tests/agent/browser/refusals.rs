use serde_json::json;

use super::support::{
    COVERED, FAILED, INVALID, MAX_ANSWER, NO_ANSWER, NO_ELEMENT, NO_PAGE, NO_PAGE_OPEN, NOT_TEXT,
    TAB_GONE, call_answer, ok_answer, tool,
};
use crate::support::browser::{self, data_event, end_event, start_event};
use crate::support::grpc_web::{self, GrpcWebServer, Reply};

#[tokio::test]
async fn browser_refusals_and_broken_answers_are_fixed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let refusals = [
        (
            "browser_open",
            json!({"url": "http://example.test/"}),
            "no_page",
            NO_PAGE,
        ),
        ("browser_state", json!({}), "tab_gone", TAB_GONE),
        (
            "browser_click",
            json!({"selector": "#x"}),
            "no_element",
            NO_ELEMENT,
        ),
        (
            "browser_type",
            json!({"selector": "#x", "text": "a"}),
            "bad_selector",
            INVALID,
        ),
        (
            "browser_click",
            json!({"selector": "#x"}),
            "covered",
            COVERED,
        ),
        (
            "browser_click",
            json!({"selector": "#x"}),
            "no_page_open",
            NO_PAGE_OPEN,
        ),
        (
            "browser_type",
            json!({"selector": "#x", "text": "a"}),
            "not_text",
            NOT_TEXT,
        ),
        (
            "browser_eval",
            json!({"script": "1"}),
            "value_too_large",
            "The file is too large.",
        ),
    ];
    for (name, args, code, message) in refusals {
        let answer = json!({"ok": false, "error": code});
        let response = call_answer(&harness, id, name, args, answer).await;
        let status = if code == "value_too_large" { 413 } else { 400 };
        let error_code = if status == 413 {
            "file_too_large"
        } else {
            "invalid_input"
        };
        crate::support::assert_json(
            &response,
            status,
            &crate::support::error_body(error_code, message),
        );
    }
    let response = call_answer(
        &harness,
        id,
        "browser_state",
        json!({}),
        json!({"ok": false, "error": "no_answer"}),
    )
    .await;
    crate::support::assert_json(
        &response,
        500,
        &crate::support::error_body("backend_failed", NO_ANSWER),
    );
    let response = call_answer(
        &harness,
        id,
        "browser_eval",
        json!({"script": "1"}),
        ok_answer(json!({"error": "e".repeat(501)})),
    )
    .await;
    crate::support::assert_json(
        &response,
        500,
        &crate::support::error_body("backend_failed", FAILED),
    );
    for raw in [b"not json".to_vec(), Vec::new(), b"{\"ok\":true}".to_vec()] {
        browser::raw_answers(&harness, vec![raw]);
        let response = tool(&harness, id, "browser_state", json!({})).await;
        crate::support::assert_json(
            &response,
            500,
            &crate::support::error_body("backend_failed", FAILED),
        );
    }
    browser::raw_answers(&harness, vec![vec![b'x'; MAX_ANSWER + 1]]);
    let response = tool(&harness, id, "browser_state", json!({})).await;
    crate::support::assert_json(
        &response,
        500,
        &crate::support::error_body("backend_failed", FAILED),
    );
    let response = call_answer(
        &harness,
        id,
        "browser_eval",
        json!({"script": "1"}),
        ok_answer(json!({"value": "v".repeat(64 * 1024 + 1)})),
    )
    .await;
    crate::support::assert_json(
        &response,
        413,
        &crate::support::error_body("file_too_large", "The file is too large."),
    );
}

#[tokio::test]
async fn browser_dropped_answer_bytes_are_backend_failed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let server = GrpcWebServer::start(move |path, _payload| {
        if path.ends_with("/StartProcess") {
            return Reply::ok(vec![
                start_event(4242),
                data_event(0, b"{\"ok\":true,"),
                data_event(20, b"\"result\":{}}"),
                end_event(Some(0)),
            ]);
        }
        if path.ends_with("/SendInput") || path.ends_with("/CloseStdin") {
            return Reply::ok(vec![Vec::new()]);
        }
        Reply::error(12)
    })
    .await;
    let client = grpc_web::client(&server.url()).await;
    harness.fake.set_client(id, client);
    let response = tool(&harness, id, "browser_eval", json!({"script": "1"})).await;
    crate::support::assert_json(
        &response,
        500,
        &crate::support::error_body("backend_failed", FAILED),
    );
}
