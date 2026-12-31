use serde_json::{Value, json};

use super::support::{FAILED, TAB, call_answer, ok_answer};

fn element(name: &str, value: &str, role: &str) -> Value {
    json!({
        "selector": "#field",
        "role": role,
        "name": name,
        "value": value,
        "x": 1.0,
        "y": 2.0,
        "width": 3.0,
        "height": 4.0
    })
}

fn state_answer(
    tab_title: &str,
    tab_url: &str,
    title: &str,
    url: &str,
    element: Value,
    text: &str,
) -> Value {
    ok_answer(json!({
        "tabs": [{"tabId": TAB, "title": tab_title, "url": tab_url}],
        "page": {
            "tabId": TAB,
            "url": url,
            "title": title,
            "loading": false,
            "text": text,
            "elements": [element],
            "truncated": true
        }
    }))
}

#[tokio::test]
async fn browser_answers_over_string_limits_are_backend_failed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let ok_url = "https://example.test/";
    let long_title = "t".repeat(501);
    let long_url = "u".repeat(8193);
    let long_name = "n".repeat(201);
    let long_value = "v".repeat(1001);
    let long_text = "x".repeat(32 * 1024 + 1);
    let plain = || element("name", "value", "textbox");
    let open_title = ok_answer(json!({
        "tabId": TAB,
        "url": ok_url,
        "title": &long_title,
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
        "url": &long_url,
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
        state_answer("tab", ok_url, &long_title, ok_url, plain(), "text"),
        state_answer("tab", ok_url, "title", &long_url, plain(), "text"),
        state_answer(&long_title, ok_url, "title", ok_url, plain(), "text"),
        state_answer("tab", &long_url, "title", ok_url, plain(), "text"),
        state_answer(
            "tab",
            ok_url,
            "title",
            ok_url,
            element(&long_name, "value", "textbox"),
            "text",
        ),
        state_answer(
            "tab",
            ok_url,
            "title",
            ok_url,
            element("name", &long_value, "textbox"),
            "text",
        ),
        state_answer(
            "tab",
            ok_url,
            "title",
            ok_url,
            element("name", "secret", "password"),
            "text",
        ),
        state_answer("tab", ok_url, "title", ok_url, plain(), &long_text),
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
    let name = "é".repeat(200);
    let value = "é".repeat(1000);
    let text = "x".repeat(32 * 1024);
    let answer = state_answer(
        "tab",
        "https://example.test/",
        &title,
        &url,
        element(&name, &value, "textbox"),
        &text,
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
