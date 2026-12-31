use std::time::{Duration, Instant};

use pasokon_core::SpaceId;
use serde_json::json;

use super::support::{NO_ANSWER, TAB_GONE, evaluate, focus_chromium, open_tab, tool_error};
use crate::tools::{Deploy, tool, tool_ok};

pub async fn run(deploy: &Deploy, id: SpaceId, base: &str) {
    let page2 = open_tab(deploy, id, &format!("{base}/page2.html"), true).await;
    let page2_tab = page2["tabId"].as_str().expect("page2 tab").to_string();
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": page2_tab})).await;
    assert_eq!(state["page"]["title"], "Page Two");
    assert!(state["tabs"].as_array().unwrap().len() >= 2);
    tool_ok(
        deploy,
        id,
        "browser_click",
        json!({"tabId": page2_tab, "selector": "#safe"}),
    )
    .await;
    focus_chromium(deploy, id).await;
    tool_ok(
        deploy,
        id,
        "press_key",
        json!({"key": "w", "modifiers": ["ctrl"]}),
    )
    .await;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let response = tool(deploy, id, "browser_state", json!({"tabId": page2_tab})).await;
        if response.status == 400 {
            tool_error(&response, 400, "invalid_input", TAB_GONE).await;
            break;
        }
        assert!(Instant::now() < deadline, "tab was not closed by Ctrl+W");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let state = tool_ok(deploy, id, "browser_state", json!({})).await;
    let tabs = state["tabs"].as_array().expect("tabs");
    assert!(!tabs.iter().any(|item| item["tabId"] == page2_tab));

    let alert = open_tab(deploy, id, &format!("{base}/alert.html"), false).await;
    let alert_tab = alert["tabId"].as_str().expect("alert tab").to_string();
    let click = tool(
        deploy,
        id,
        "browser_click",
        json!({"tabId": alert_tab, "selector": "#alert"}),
    )
    .await;
    if click.status != 200 {
        tool_error(&click, 500, "backend_failed", NO_ANSWER).await;
    }
    let started = Instant::now();
    let response = tool(deploy, id, "browser_state", json!({"tabId": alert_tab})).await;
    let elapsed = started.elapsed();
    tool_error(&response, 500, "backend_failed", NO_ANSWER).await;
    assert!(elapsed >= Duration::from_secs(4), "waited: {elapsed:?}");
    focus_chromium(deploy, id).await;
    tool_ok(deploy, id, "press_key", json!({"key": "enter"})).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let response = tool(deploy, id, "browser_state", json!({"tabId": alert_tab})).await;
    if response.status != 200 {
        focus_chromium(deploy, id).await;
        tool_ok(deploy, id, "press_key", json!({"key": "escape"})).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let state = tool_ok(deploy, id, "browser_state", json!({"tabId": alert_tab})).await;
        assert_eq!(state["page"]["title"], "Alert");
    }
    let sum = evaluate(deploy, id, &alert_tab, "1 + 1").await;
    assert_eq!(sum["value"], 2);

    let started = Instant::now();
    let hanging = open_tab(deploy, id, &format!("{base}/hang"), true).await;
    let elapsed = started.elapsed();
    assert_eq!(hanging["loading"], true);
    assert!(
        elapsed < Duration::from_secs(15),
        "open waited at most 10s: {elapsed:?}"
    );

    let slow = open_tab(deploy, id, &format!("{base}/page2.html"), true).await;
    let slow_tab = slow["tabId"].as_str().expect("slow tab").to_string();
    let other = open_tab(deploy, id, &format!("{base}/"), true).await;
    let other_tab = other["tabId"].as_str().expect("other tab").to_string();
    let started = Instant::now();
    let response = tool(
        deploy,
        id,
        "browser_eval",
        json!({"tabId": slow_tab, "script": "while (true) {}"}),
    )
    .await;
    let elapsed = started.elapsed();
    tool_error(&response, 500, "backend_failed", NO_ANSWER).await;
    assert!(
        elapsed >= Duration::from_secs(9),
        "eval waited: {elapsed:?}"
    );
    let alive = evaluate(deploy, id, &other_tab, "1 + 1").await;
    assert_eq!(alive["value"], 2);
}
