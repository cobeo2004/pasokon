use std::collections::BTreeSet;
use std::process::Command;
use std::time::Duration;

use cua_spacesd_client::{Command as CuaCommand, SpacesdClient};
use pasokon_core::SpaceId;
use serde_json::{Value, json};

use crate::http;
use crate::tools::{Deploy, tool_ok, wait_space};

pub const NO_ANSWER: &str = "The page does not answer. It may show a dialog: take a screenshot.";
pub const NO_PAGE_OPEN: &str = "No page is open. Use browser_open first.";
pub const NOT_TEXT: &str = "That element does not take text.";
pub const COVERED: &str = "Something covers that element.";
pub const TAB_GONE: &str = "That tab is not open any more.";

pub async fn create_space(deploy: &Deploy, name: &str) -> SpaceId {
    let created = crate::tools::op(
        deploy.port,
        &deploy.operator,
        "POST",
        "/v1/operator/spaces",
        json!({"name": name, "workspace": null}),
    )
    .await;
    assert_eq!(created.status, 200, "create: {}", created.text());
    let id = SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("id");
    wait_space(deploy, id, "running").await;
    id
}

pub async fn exec_text(deploy: &Deploy, id: SpaceId, command: &str) -> String {
    let result = tool_ok(deploy, id, "exec", json!({"command": command})).await;
    assert_eq!(result["exitCode"], 0, "exec {command}: {result}");
    result["stdout"].as_str().unwrap_or("").to_string()
}

pub async fn exec_ok(raw: &SpacesdClient, command: &str) -> bool {
    raw.run(CuaCommand::shell(command).timeout(Duration::from_secs(5)))
        .await
        .is_ok_and(|output| output.success())
}

pub async fn raw_python(raw: &SpacesdClient, script: &str) -> bool {
    raw.run(
        CuaCommand::new("python3")
            .arg("-c")
            .arg(script)
            .timeout(Duration::from_secs(5)),
    )
    .await
    .is_ok_and(|output| output.success())
}

pub async fn chromium_count(deploy: &Deploy, id: SpaceId) -> usize {
    let command = "ps -eo args | grep -- '--[r]emote-debugging-port=0' \
        | grep -v -- '--type=' | grep -v '^python3 ' | wc -l";
    let text = exec_text(deploy, id, command).await;
    text.trim().parse().unwrap_or(0)
}

pub async fn chromium_sessions(deploy: &Deploy, id: SpaceId) -> (usize, usize) {
    let command = "ps -eo pid=,sid=,args= \
        | grep -- '--[r]emote-debugging-port=0' | grep -v -- '--type=' || true";
    let text = exec_text(deploy, id, command).await;
    let mut mains = 0;
    let mut leaders = 0;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(pid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let Some(sid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let Some(program) = parts.next() else {
            continue;
        };
        if program == "python3" || program.ends_with("/python3") {
            continue;
        }
        mains += 1;
        if sid == pid {
            leaders += 1;
        }
    }
    (mains, leaders)
}

pub fn listening_ports() -> BTreeSet<String> {
    let pid = std::process::id().to_string();
    let output = Command::new("lsof")
        .args(["-nP", "-a", "-p", &pid, "-iTCP", "-sTCP:LISTEN"])
        .output()
        .expect("run lsof");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().nth(8).map(str::to_string))
        .collect()
}

pub fn valid_tab_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
}

pub async fn focus_chromium(deploy: &Deploy, id: SpaceId) {
    let windows = tool_ok(deploy, id, "list_windows", json!({})).await;
    let window = windows
        .as_array()
        .and_then(|list| {
            list.iter().find(|window| {
                let title = window["title"].as_str().unwrap_or("").to_ascii_lowercase();
                let app = window["app"].as_str().unwrap_or("").to_ascii_lowercase();
                title.contains("chromium") || app.contains("chromium")
            })
        })
        .cloned()
        .expect("chromium window");
    let window_id = window["windowId"].as_str().expect("windowId").to_string();
    tool_ok(deploy, id, "focus_window", json!({"windowId": window_id})).await;
}

pub async fn open_tab(deploy: &Deploy, id: SpaceId, url: &str, new_tab: bool) -> Value {
    tool_ok(
        deploy,
        id,
        "browser_open",
        json!({"url": url, "newTab": new_tab}),
    )
    .await
}

pub fn spawn_open(
    deploy: &Deploy,
    id: SpaceId,
    url: &str,
) -> tokio::task::JoinHandle<http::Response> {
    let port = deploy.port;
    let headers = http::headers(port, &deploy.agent);
    let payload = json!({
        "space": {"id": id.to_string()},
        "agent": serde_json::from_str::<Value>(crate::tools::AGENT).expect("agent"),
        "args": {"url": url, "newTab": true},
    })
    .to_string();
    tokio::spawn(async move {
        http::request(
            port,
            "POST",
            "/v1/agent/tools/browser_open",
            &headers,
            payload.as_bytes(),
        )
        .await
    })
}

pub async fn evaluate(deploy: &Deploy, id: SpaceId, tab_id: &str, script: &str) -> Value {
    tool_ok(
        deploy,
        id,
        "browser_eval",
        json!({"tabId": tab_id, "script": script}),
    )
    .await
}

pub async fn tool_error(response: &http::Response, status: u16, code: &str, message: &str) {
    assert_eq!(response.status, status, "body: {}", response.text());
    assert_eq!(
        response.json(),
        json!({"error": {"code": code, "message": message}}),
        "body: {}",
        response.text()
    );
}

pub async fn tool_result(response: &http::Response) -> Value {
    assert_eq!(response.status, 200, "body: {}", response.text());
    response.json()["result"].clone()
}
