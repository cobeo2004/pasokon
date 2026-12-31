use std::time::{Duration, Instant};

use pasokon_core::SpaceId;
use serde_json::json;

use super::support::{evaluate, open_tab};
use crate::tools::{Deploy, tool_ok};

pub async fn run(deploy: &Deploy, id: SpaceId, base: &str) {
    let page = open_tab(deploy, id, &format!("{base}/"), false).await;
    let tab = page["tabId"].as_str().expect("tabId").to_string();
    assert_eq!(page["title"], "Page One");
    assert_eq!(page["loading"], false);
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": tab})).await;
    assert_eq!(state["page"]["title"], "Page One");
    let text = state["page"]["text"].as_str().unwrap_or("");
    assert!(text.contains("Page one"));
    let elements = state["page"]["elements"].as_array().expect("elements");
    assert!(
        elements
            .iter()
            .any(|el| el["selector"] == "#go" && el["role"] == "button")
    );
    assert!(
        elements
            .iter()
            .any(|el| el["selector"] == "#field" && el["role"] == "textbox")
    );
    let tabs = state["tabs"].as_array().expect("tabs");
    assert!(tabs.iter().any(|item| item["tabId"] == tab));
    for element in elements {
        let selector = element["selector"].as_str().expect("selector");
        let script = format!("document.querySelectorAll({}).length", json!(selector));
        let count = evaluate(deploy, id, &tab, &script).await;
        assert_eq!(count["value"], 1, "selector finds one element: {selector}");
    }
    let clicked = tool_ok(
        deploy,
        id,
        "browser_click",
        json!({"tabId": tab, "selector": "#go"}),
    )
    .await;
    assert!(clicked["x"].is_number() && clicked["y"].is_number());
    let out_script = "document.getElementById('out').textContent";
    let out = evaluate(deploy, id, &tab, out_script).await;
    assert_eq!(out["value"], "clicked");
    let xy = tool_ok(
        deploy,
        id,
        "browser_click",
        json!({"tabId": tab, "x": 10.5, "y": 12.5}),
    )
    .await;
    assert_eq!(xy, json!({"x": 10.5, "y": 12.5}));
    let thrown = tool_ok(
        deploy,
        id,
        "browser_eval",
        json!({
            "tabId": tab,
            "script": "(() => { throw new Error('boom live'); })()"
        }),
    )
    .await;
    assert!(thrown.get("value").is_none());
    let error = thrown["error"].as_str().expect("script error");
    assert!(error.contains("boom live"), "{thrown}");

    let form = open_tab(deploy, id, &format!("{base}/form.html"), false).await;
    let form_tab = form["tabId"].as_str().expect("form tab").to_string();
    tool_ok(
        deploy,
        id,
        "browser_type",
        json!({
            "tabId": form_tab,
            "selector": "#name",
            "text": "Grüße 😀"
        }),
    )
    .await;
    let name_value = evaluate(
        deploy,
        id,
        &form_tab,
        "document.querySelector('#name').value",
    )
    .await;
    assert_eq!(name_value["value"], "Grüße 😀");
    tool_ok(
        deploy,
        id,
        "browser_type",
        json!({
            "tabId": form_tab,
            "selector": "#note",
            "text": "new note",
            "clear": true
        }),
    )
    .await;
    let note_value = evaluate(
        deploy,
        id,
        &form_tab,
        "document.querySelector('#note').value",
    )
    .await;
    assert_eq!(note_value["value"], "new note");
    tool_ok(
        deploy,
        id,
        "browser_type",
        json!({
            "tabId": form_tab,
            "selector": "#name",
            "text": "Grüße 😀",
            "clear": true,
            "submit": true
        }),
    )
    .await;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let state = tool_ok(deploy, id, "browser_state", json!({"tabId": form_tab})).await;
        let url = state["page"]["url"].as_str().unwrap_or("");
        if url.contains("/submitted") {
            break;
        }
        assert!(Instant::now() < deadline, "form did not submit: {state}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let script = "document.getElementById('result').textContent";
    let result = evaluate(deploy, id, &form_tab, script).await;
    assert_eq!(result["value"], "Grüße 😀");
}
