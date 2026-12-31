use serde_json::json;

use super::support::{MISSING, TAB, invalid, missing};

#[tokio::test]
async fn browser_arguments_inside_and_outside_limits() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let prefix = "https://example.test/";
    let max_url = format!("{prefix}{}", "a".repeat(8192 - prefix.len()));
    let too_long_url = format!("{max_url}a");
    missing(
        &harness,
        "browser_open",
        json!({"url": "about:blank", "newTab": false}),
    )
    .await;
    missing(
        &harness,
        "browser_open",
        json!({"url": "http://example.test/"}),
    )
    .await;
    missing(&harness, "browser_open", json!({"url": max_url})).await;
    for args in [
        json!({"url": ""}),
        json!({"url": "ftp://example.test/"}),
        json!({"url": "file:///etc/passwd"}),
        json!({"url": "http:/example.test"}),
        json!({"url": "about:blankx"}),
        json!({"url": "http://example.test/\n"}),
        json!({"url": "http://example.test/\u{0}"}),
        json!({"url": "http://example.test/\u{7f}"}),
        json!({"url": too_long_url}),
        json!({"url": "about:blank", "newTab": "yes"}),
        json!({"url": "about:blank", "extra": true}),
    ] {
        invalid(&harness, id, "browser_open", args).await;
    }
    missing(&harness, "browser_state", json!({})).await;
    missing(&harness, "browser_state", json!({"tabId": TAB})).await;
    for args in [
        json!({"tabId": "abc"}),
        json!({"tabId": "0123456789abcdef0123456789abcdef"}),
        json!({"tabId": "G123456789ABCDEF0123456789ABCDEF"}),
        json!({"tabId": 7}),
        json!({"tabId": TAB, "extra": 1}),
    ] {
        invalid(&harness, id, "browser_state", args).await;
    }
    missing(&harness, "browser_click", json!({"selector": "#a"})).await;
    missing(
        &harness,
        "browser_click",
        json!({
            "tabId": TAB,
            "x": 1.5,
            "y": -2.0,
            "button": "middle",
            "count": 3
        }),
    )
    .await;
    for args in [
        json!({}),
        json!({"selector": ""}),
        json!({"selector": "#a", "x": 1, "y": 2}),
        json!({"selector": "#a", "x": 1}),
        json!({"x": 1}),
        json!({"x": 1, "y": 2, "count": 0}),
        json!({"x": 1, "y": 2, "count": 4}),
        json!({"x": 1, "y": 2, "button": "back"}),
        json!({"x": "1", "y": 2}),
        json!({"tabId": "nope", "selector": "#a"}),
        json!({"selector": "#a", "extra": 1}),
    ] {
        invalid(&harness, id, "browser_click", args).await;
    }
    missing(&harness, "browser_type", json!({"text": "a"})).await;
    missing(&harness, "browser_type", json!({"text": ""})).await;
    missing(
        &harness,
        "browser_type",
        json!({
            "text": "a".repeat(10_000),
            "selector": "#a",
            "clear": true,
            "submit": true
        }),
    )
    .await;
    for args in [
        json!({"text": "a".repeat(10_001)}),
        json!({"text": "a", "selector": ""}),
        json!({"text": "a", "clear": "yes"}),
        json!({"text": "a", "submit": 1}),
        json!({"text": "a", "tabId": "nope"}),
        json!({"text": "a", "extra": 1}),
    ] {
        invalid(&harness, id, "browser_type", args).await;
    }
    missing(&harness, "browser_eval", json!({"script": ""})).await;
    missing(
        &harness,
        "browser_eval",
        json!({"script": "a".repeat(32_768), "tabId": TAB}),
    )
    .await;
    for args in [
        json!({"script": "a".repeat(32_769)}),
        json!({"script": "1", "tabId": "nope"}),
        json!({"script": "1", "extra": 1}),
    ] {
        invalid(&harness, id, "browser_eval", args).await;
    }
    let started = crate::support::calls::started_count(&harness);
    assert_eq!(
        started, 0,
        "no helper started for missing spaces or bad args"
    );
    let response = harness
        .tool(
            "browser_open",
            json!({"id": MISSING}),
            crate::support::agent("a", "A"),
            json!({"url": "about:blank"}),
        )
        .await;
    crate::support::assert_json(
        &response,
        404,
        &crate::support::error_body("space_not_found", "Space not found."),
    );
}
