use pasokon_core::SpaceId;
use serde_json::json;

use super::support::{NOT_TEXT, evaluate, open_tab, tool_error};
use crate::tools::{Deploy, tool, tool_ok};

pub async fn run(deploy: &Deploy, id: SpaceId, base: &str) {
    let smooth = open_tab(deploy, id, &format!("{base}/smooth.html"), false).await;
    let smooth_tab = smooth["tabId"].as_str().expect("smooth tab").to_string();
    let clicked = tool_ok(
        deploy,
        id,
        "browser_click",
        json!({"tabId": smooth_tab, "selector": "#smooth"}),
    )
    .await;
    assert!(clicked["x"].is_number() && clicked["y"].is_number());
    let title = evaluate(deploy, id, &smooth_tab, "document.title").await;
    assert_eq!(title["value"], "Smooth clicked");

    let wrap = open_tab(deploy, id, &format!("{base}/wrap.html"), false).await;
    let wrap_tab = wrap["tabId"].as_str().expect("wrap tab").to_string();
    let clicked = tool_ok(
        deploy,
        id,
        "browser_click",
        json!({"tabId": wrap_tab, "selector": "#wrap"}),
    )
    .await;
    assert!(clicked["x"].is_number() && clicked["y"].is_number());
    let wrapped = evaluate(
        deploy,
        id,
        &wrap_tab,
        "document.getElementById('wrapped').textContent",
    )
    .await;
    assert_eq!(wrapped["value"], "wrapped clicked");

    let dbl = open_tab(deploy, id, &format!("{base}/dblclick.html"), false).await;
    let dbl_tab = dbl["tabId"].as_str().expect("dblclick tab").to_string();
    tool_ok(
        deploy,
        id,
        "browser_click",
        json!({"tabId": dbl_tab, "selector": "#two", "count": 2}),
    )
    .await;
    let script = "window.counts.two.click + ',' + window.counts.two.dbl";
    let counts = evaluate(deploy, id, &dbl_tab, script).await;
    assert_eq!(counts["value"], "2,1");
    tool_ok(
        deploy,
        id,
        "browser_click",
        json!({"tabId": dbl_tab, "selector": "#three", "count": 3}),
    )
    .await;
    let script = "window.counts.three.click + ',' + window.counts.three.dbl";
    let counts = evaluate(deploy, id, &dbl_tab, script).await;
    assert_eq!(counts["value"], "3,1");

    let typing = open_tab(deploy, id, &format!("{base}/type.html"), false).await;
    let type_tab = typing["tabId"].as_str().expect("type tab").to_string();
    for selector in ["#disabled", "#readonly", "#plain"] {
        let response = tool(
            deploy,
            id,
            "browser_type",
            json!({
                "tabId": type_tab,
                "selector": selector,
                "text": "typed"
            }),
        )
        .await;
        tool_error(&response, 400, "invalid_input", NOT_TEXT).await;
    }
    let script = "document.querySelector('#disabled').value + ',' +
        document.querySelector('#readonly').value";
    let values = evaluate(deploy, id, &type_tab, script).await;
    assert_eq!(values["value"], "stay,stay");
    let editable = tool_ok(
        deploy,
        id,
        "browser_type",
        json!({
            "tabId": type_tab,
            "selector": "#editable",
            "text": "ok"
        }),
    )
    .await;
    assert_eq!(editable, json!({}));
    let script = "document.querySelector('#editable').value";
    let value = evaluate(deploy, id, &type_tab, script).await;
    assert_eq!(value["value"], "ok");
    evaluate(
        deploy,
        id,
        &type_tab,
        "document.getElementById('readonly').focus(); 1",
    )
    .await;
    let cleared = tool_ok(
        deploy,
        id,
        "browser_type",
        json!({"tabId": type_tab, "text": "", "clear": true}),
    )
    .await;
    assert_eq!(cleared, json!({}));
    let readonly = evaluate(
        deploy,
        id,
        &type_tab,
        "document.getElementById('readonly').value",
    )
    .await;
    assert_eq!(readonly["value"], "stay");

    let moving = open_tab(deploy, id, &format!("{base}/move.html"), false).await;
    let moving_tab = moving["tabId"].as_str().expect("move tab").to_string();
    let response = tool(
        deploy,
        id,
        "browser_type",
        json!({
            "tabId": moving_tab,
            "selector": "#a",
            "text": "typed",
            "clear": true
        }),
    )
    .await;
    tool_error(&response, 400, "invalid_input", NOT_TEXT).await;
    let script = "document.getElementById('a').value + ',' + \
        document.getElementById('b').value";
    let values = evaluate(deploy, id, &moving_tab, script).await;
    assert_eq!(values["value"], ",");
}
