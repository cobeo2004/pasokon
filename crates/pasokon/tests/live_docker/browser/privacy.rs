use pasokon_core::SpaceId;
use serde_json::json;

use super::support::open_tab;
use crate::tools::{Deploy, tool_ok};

pub async fn run(deploy: &Deploy, id: SpaceId, base: &str) {
    let empty = open_tab(deploy, id, &format!("{base}/empty.html"), false).await;
    let empty_tab = empty["tabId"].as_str().expect("empty tab").to_string();
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": empty_tab})).await;
    let text = state["page"]["text"].as_str().expect("empty text");
    assert!(text.trim().is_empty(), "page text: {text:?}");
    let serialised = serde_json::to_string(&state).unwrap();
    for marker in ["STYLE-SOURCE", "SCRIPT-SOURCE"] {
        assert!(!serialised.contains(marker), "source left state: {marker}");
    }

    let password = open_tab(deploy, id, &format!("{base}/password.html"), false).await;
    let password_tab = password["tabId"]
        .as_str()
        .expect("password tab")
        .to_string();
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": password_tab})).await;
    let serialised = serde_json::to_string(&state).unwrap();
    let secrets = [
        "s3cr3t-pw",
        "shown-secret",
        "current-secret",
        "SECRET-TA",
        "SECRET-CE",
        "SECRET-LAB",
        "SECRET-BY",
        "SECRET-NAMED",
        "SECRET-INNER",
        "SECRET-NEST",
    ];
    for secret in secrets {
        assert!(!serialised.contains(secret), "secret left state: {secret}");
    }
    let elements = state["page"]["elements"].as_array().expect("elements");
    for selector in ["#pw", "#pwt", "#pwc", "#ta-secret", "#ce-secret"] {
        let item = elements
            .iter()
            .find(|el| el["selector"] == selector)
            .expect("password element");
        assert_eq!(item["role"], "password", "{selector}");
        assert!(item["value"].is_null(), "{selector}");
    }
    for (selector, name) in [
        ("#by-label", "Pass"),
        ("#by-aria", "Named"),
        ("#wrap-named", "Wrap"),
        ("#inside-label", "Inner"),
    ] {
        let item = elements
            .iter()
            .find(|el| el["selector"] == selector)
            .expect("named element");
        assert_eq!(item["name"], name, "{selector}");
    }
    let plain = elements
        .iter()
        .find(|el| el["selector"] == "#plain")
        .expect("plain element");
    assert_eq!(plain["role"], "textbox");
    assert_eq!(plain["value"], "shown");

    let text_page = open_tab(deploy, id, &format!("{base}/text.html"), false).await;
    let text_tab = text_page["tabId"].as_str().expect("text tab").to_string();
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": text_tab})).await;
    let text = state["page"]["text"].as_str().expect("text");
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(lines, ["First paragraph", "Second paragraph"], "{text}");
    assert!(!text.contains("Hidden text"), "{text}");

    let surrogate = open_tab(deploy, id, &format!("{base}/surrogate.html"), false).await;
    let surrogate_tab = surrogate["tabId"]
        .as_str()
        .expect("surrogate tab")
        .to_string();
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": surrogate_tab})).await;
    let replacing = "\u{fffd}";
    let title = state["page"]["title"].as_str().expect("title");
    assert!(title.contains(replacing), "title: {title}");
    let text = state["page"]["text"].as_str().expect("text");
    assert!(text.contains(replacing), "text: {text}");
    let elements = state["page"]["elements"].as_array().expect("elements");
    let broken = elements
        .iter()
        .find(|el| el["selector"] == "#broken")
        .expect("broken field");
    let value = broken["value"].as_str().expect("broken value");
    assert!(value.contains(replacing), "value: {value}");
    let script = "\"bad \\ud83d value\"";
    let result = tool_ok(
        deploy,
        id,
        "browser_eval",
        json!({"tabId": surrogate_tab, "script": script}),
    )
    .await;
    assert_eq!(result["value"], "bad \u{fffd} value");
}
