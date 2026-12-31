use pasokon_core::SpaceId;
use serde_json::json;

use super::support::{COVERED, evaluate, open_tab, tool_error};
use crate::tools::{Deploy, tool, tool_ok};

pub async fn run(deploy: &Deploy, id: SpaceId, base: &str) {
    let covered = open_tab(deploy, id, &format!("{base}/covered.html"), false).await;
    let covered_tab = covered["tabId"].as_str().expect("covered tab").to_string();
    let response = tool(
        deploy,
        id,
        "browser_click",
        json!({"tabId": covered_tab, "selector": "#covered"}),
    )
    .await;
    tool_error(&response, 400, "invalid_input", COVERED).await;

    let long = open_tab(deploy, id, &format!("{base}/long.html"), false).await;
    let long_tab = long["tabId"].as_str().expect("long tab").to_string();
    let height = evaluate(deploy, id, &long_tab, "window.innerHeight").await;
    let inner_height = height["value"].as_f64().expect("innerHeight");
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": long_tab})).await;
    let far = state["page"]["elements"]
        .as_array()
        .and_then(|list| list.iter().find(|el| el["selector"] == "#far"))
        .cloned()
        .expect("far element");
    assert!(
        far["y"].as_f64().expect("y") > inner_height,
        "far element starts below fold: {far}"
    );
    let clicked = tool_ok(
        deploy,
        id,
        "browser_click",
        json!({"tabId": long_tab, "selector": "#far"}),
    )
    .await;
    let y = clicked["y"].as_f64().expect("click y");
    assert!(
        (0.0..=inner_height).contains(&y),
        "click scrolls into view: {clicked}"
    );
    let title = evaluate(deploy, id, &long_tab, "document.title").await;
    assert_eq!(title["value"], "Far clicked");
    for index in 0..8 {
        let url = format!("{base}/long.html?round={index}");
        let page = open_tab(deploy, id, &url, false).await;
        let round_tab = page["tabId"].as_str().expect("round tab").to_string();
        let clicked = tool_ok(
            deploy,
            id,
            "browser_click",
            json!({"tabId": round_tab, "selector": "#far"}),
        )
        .await;
        assert!(clicked["x"].is_number() && clicked["y"].is_number());
        let title = evaluate(deploy, id, &round_tab, "document.title").await;
        assert_eq!(title["value"], "Far clicked", "round {index}");
    }

    let sizes = open_tab(deploy, id, &format!("{base}/sizes.html"), false).await;
    let sizes_tab = sizes["tabId"].as_str().expect("sizes tab").to_string();
    let open_title = sizes["title"].as_str().expect("open title");
    assert_eq!(open_title.chars().count(), 500);
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": sizes_tab})).await;
    let page = &state["page"];
    assert_eq!(page["title"].as_str().expect("title").chars().count(), 500);
    let tab_title = state["tabs"][0]["title"].as_str().expect("tab title");
    assert_eq!(tab_title.chars().count(), 500);
    let elements = page["elements"].as_array().expect("elements");
    let big = elements
        .iter()
        .find(|el| el["selector"] == "#big")
        .expect("big input");
    assert_eq!(big["name"].as_str().expect("name").chars().count(), 200);
    let area = elements
        .iter()
        .find(|el| el["selector"] == "#area")
        .expect("area");
    assert_eq!(area["value"].as_str().expect("value").chars().count(), 1000);
    assert_eq!(page["truncated"], true);

    let long_url = open_tab(deploy, id, &format!("{base}/longurl"), false).await;
    let long_url_tab = long_url["tabId"].as_str().expect("longurl tab").to_string();
    let open_url = long_url["url"].as_str().expect("open url");
    assert_eq!(open_url.chars().count(), 8192);
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": long_url_tab})).await;
    assert_eq!(
        state["page"]["url"]
            .as_str()
            .expect("page url")
            .chars()
            .count(),
        8192
    );
    assert_eq!(state["page"]["truncated"], true);

    let hash_page = open_tab(deploy, id, &format!("{base}/"), false).await;
    let hash_tab = hash_page["tabId"].as_str().expect("hash tab").to_string();
    let script = "location.hash = 'x'.repeat(1200000); 0";
    let value = evaluate(deploy, id, &hash_tab, script).await;
    assert_eq!(value["value"], 0);
    let other = open_tab(deploy, id, &format!("{base}/page2.html"), true).await;
    let other_tab = other["tabId"].as_str().expect("hash other tab").to_string();
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": other_tab})).await;
    assert_eq!(state["page"]["title"], "Page Two");
    assert!(
        state["tabs"]
            .as_array()
            .expect("tabs")
            .iter()
            .any(|tab| { tab["tabId"] == hash_tab })
    );
}
