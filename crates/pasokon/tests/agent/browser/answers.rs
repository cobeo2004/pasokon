use serde_json::json;

use super::support::{FAILED, TAB, call_answer, ok_answer};

fn state_answer(
    tab_title: String,
    tab_url: String,
    title: String,
    url: String,
    name: String,
    value: String,
    text: String,
    role: &str,
) -> serde_json::Value {
    ok_answer(json!({
        "tabs": [{"tabId": TAB, "title": tab_title, "url": tab_url}],
        "page": {
            "tabId": TAB,
            "url": url,
            "title": title,
            "loading": false,
            "text": text,
            "elements": [{
                "selector": "#field",
                "role": role,
                "name": name,
                "value": value,
                "x": 1.0,
                "y": 2.0,
                "width": 3.0,
                "height": 4.0
            }],
            "truncated": true
        }
    }))
}

#[tokio::test]
async fn browser_answers_over_string_limits_are_backend_failed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let ok_url = "https://example.test/";
    let open_title = ok_answer(json!({
        "tabId": TAB,
        "url": ok_url,
        "title": "t".repeat(501),
        "loading": false
    }));
    let response = call_answer(
        &harness,
        id,
        "browser_open",
        json!({"url": "about:blank"}),
        open_title,
    )
    .await;
    crate::support::assert_json(
        &response,
        500,
        &crate::support::error_body("backend_failed", FAILED),
    );
    let open_url = ok_answer(json!({
        "tabId": TAB,
        "url": "u".repeat(8193),
        "title": "ok",
        "loading": false
    }));
    let response = call_answer(
        &harness,
        id,
        "browser_open",
        json!({"url": "about:blank"}),
        open_url,
    )
    .await;
    crate::support::assert_json(
        &response,
        500,
        &crate::support::error_body("backend_failed", FAILED),
    );
    let cases = [
        state_answer(
            "tab".to_string(),
            ok_url.to_string(),
            "t".repeat(501),
            ok_url.to_string(),
            "name".to_string(),
            "value".to_string(),
            "text".to_string(),
            "textbox",
        ),
        state_answer(
            "tab".to_string(),
            ok_url.to_string(),
            "title".to_string(),
            "u".repeat(8193),
            "name".to_string(),
            "value".to_string(),
            "text".to_string(),
            "textbox",
        ),
        state_answer(
            "t".repeat(501),
            ok_url.to_string(),
            "title".to_string(),
            ok_url.to_string(),
            "name".to_string(),
            "value".to_string(),
            "text".to_string(),
            "textbox",
        ),
        state_answer(
            "tab".to_string(),
            "u".repeat(8193),
            "title".to_string(),
            ok_url.to_string(),
            "name".to_string(),
            "value".to_string(),
            "text".to_string(),
            "textbox",
        ),
        state_answer(
            "tab".to_string(),
            ok_url.to_string(),
            "title".to_string(),
            ok_url.to_string(),
            "n".repeat(201),
            "value".to_string(),
            "text".to_string(),
            "textbox",
        ),
        state_answer(
            "tab".to_string(),
            ok_url.to_string(),
            "title".to_string(),
            ok_url.to_string(),
            "name".to_string(),
            "v".repeat(1001),
            "text".to_string(),
            "textbox",
        ),
        state_answer(
            "tab".to_string(),
            ok_url.to_string(),
            "title".to_string(),
            ok_url.to_string(),
            "name".to_string(),
            "secret".to_string(),
            "text".to_string(),
            "password",
        ),
        state_answer(
            "tab".to_string(),
            ok_url.to_string(),
            "title".to_string(),
            ok_url.to_string(),
            "name".to_string(),
            "value".to_string(),
            "x".repeat(32 * 1024 + 1),
            "textbox",
        ),
    ];
    for answer in cases {
        let response = call_answer(&harness, id, "browser_state", json!({}), answer).await;
        crate::support::assert_json(
            &response,
            500,
            &crate::support::error_body("backend_failed", FAILED),
        );
    }
}

#[tokio::test]
async fn browser_string_limits_are_in_characters_and_exact_answers_pass() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let title = "é".repeat(500);
    let url = "https://example.test/".to_string() + &"a".repeat(8192 - 21);
    let answer = state_answer(
        "tab".to_string(),
        "https://example.test/".to_string(),
        title,
        url,
        "é".repeat(200),
        "é".repeat(1000),
        "x".repeat(32 * 1024),
        "textbox",
    );
    let response = call_answer(&harness, id, "browser_state", json!({}), answer).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = &response.json()["result"];
    assert_eq!(
        result["page"]["title"]
            .as_str()
            .expect("title")
            .chars()
            .count(),
        500
    );
    assert_eq!(
        result["page"]["elements"][0]["value"]
            .as_str()
            .expect("value")
            .chars()
            .count(),
        1000
    );
}
