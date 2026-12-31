use serde_json::json;

use super::support::{TAB, TAB2, ok_answer, open_answer, tool};
use crate::results::check_result;

#[tokio::test]
async fn browser_answers_keep_their_shapes_and_helper_command_is_fixed() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let elements = json!([
        {
            "selector": "#name",
            "role": "textbox",
            "name": "Name",
            "value": "Ada",
            "x": 1.0,
            "y": 2.0,
            "width": 30.0,
            "height": 20.0
        },
        {
            "selector": "#pw",
            "role": "password",
            "name": "Password",
            "value": null,
            "x": 5.0,
            "y": 6.0,
            "width": 40.0,
            "height": 20.0
        }
    ]);
    let state = ok_answer(json!({
        "tabs": [
            {
                "tabId": TAB,
                "title": "Form",
                "url": "http://example.test/"
            },
            {
                "tabId": TAB2,
                "title": "Two",
                "url": "http://example.test/two"
            }
        ],
        "page": {
            "tabId": TAB,
            "url": "http://example.test/",
            "title": "Form",
            "loading": false,
            "text": "Hello",
            "elements": elements,
            "truncated": false
        }
    }));
    let answers = vec![
        open_answer("http://example.test/", "Form"),
        state.clone(),
        ok_answer(json!({"x": 12.5, "y": 34.0})),
        ok_answer(json!({})),
        ok_answer(json!({"value": {"a": [1, true, null]}})),
        ok_answer(json!({"error": "Error: boom"})),
    ];
    crate::support::browser::answers(&harness, answers);
    let url = "http://example.test/";
    let response = tool(&harness, id, "browser_open", json!({"url": url})).await;
    crate::support::assert_json(
        &response,
        200,
        &json!({"result": {
            "tabId": TAB,
            "url": url,
            "title": "Form",
            "loading": false
        }}),
    );
    check_result("browser_open", &response.json()["result"]);
    let response = tool(&harness, id, "browser_state", json!({})).await;
    crate::support::assert_json(&response, 200, &json!({"result": state["result"]}));
    check_result("browser_state", &response.json()["result"]);
    let response = tool(&harness, id, "browser_click", json!({"selector": "#go"})).await;
    crate::support::assert_json(&response, 200, &json!({"result": {"x": 12.5, "y": 34.0}}));
    check_result("browser_click", &response.json()["result"]);
    let response = tool(&harness, id, "browser_type", json!({"text": "hi"})).await;
    crate::support::assert_json(&response, 200, &json!({"result": {}}));
    check_result("browser_type", &response.json()["result"]);
    let response = tool(&harness, id, "browser_eval", json!({"script": "1"})).await;
    crate::support::assert_json(
        &response,
        200,
        &json!({"result": {"value": {"a": [1, true, null]}}}),
    );
    check_result("browser_eval", &response.json()["result"]);
    let response = tool(
        &harness,
        id,
        "browser_eval",
        json!({"script": "throw new Error('boom')"}),
    )
    .await;
    crate::support::assert_json(&response, 200, &json!({"result": {"error": "Error: boom"}}));
    check_result("browser_eval", &response.json()["result"]);
    let started = harness.mock.state.started_processes();
    assert_eq!(started.len(), 6);
    for request in &started {
        let config = request.config.as_ref().expect("config");
        assert_eq!(config.command, "python3");
        assert_eq!(config.args.len(), 3);
        assert_eq!(config.args[0], "-I");
        assert_eq!(config.args[1], "-c");
        assert!(config.args[2].contains("def main"));
        assert_eq!(config.cwd, "");
        assert_eq!(config.timeout.as_ref().map(|t| t.seconds), Some(30));
        assert!(request.stdin);
        assert!(request.kill_on_disconnect);
        assert!(!request.tag.is_empty());
    }
}
