use std::sync::Arc;
use std::time::{Duration, Instant};

use cua_spacesd_client::Command;
use cua_spacesd_client::pb;
use pasokon::backend::SpaceBackend;
use pasokon::daemon::{Hub, RunningServer, Store, SystemClock};
use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::http;
use crate::setup;

pub(crate) const AGENT: &str = r#"{"id":"live-agent","label":"Live Agent"}"#;
const FORM_TITLE: &str = "CUA Fixture Form";

pub(crate) struct Deploy {
    pub(crate) port: u16,
    pub(crate) operator: String,
    pub(crate) agent: String,
}

pub(crate) async fn op(
    port: u16,
    token: &str,
    method: &str,
    target: &str,
    body: Value,
) -> http::Response {
    http::request(
        port,
        method,
        target,
        &http::headers(port, token),
        body.to_string().as_bytes(),
    )
    .await
}

pub(crate) async fn tool(deploy: &Deploy, id: SpaceId, name: &str, args: Value) -> http::Response {
    let body = json!({
        "space": {"id": id.to_string()},
        "agent": serde_json::from_str::<Value>(AGENT).expect("agent"),
        "args": args,
    });
    http::request(
        deploy.port,
        "POST",
        &format!("/v1/agent/tools/{name}"),
        &http::headers(deploy.port, &deploy.agent),
        body.to_string().as_bytes(),
    )
    .await
}

pub(crate) async fn tool_ok(deploy: &Deploy, id: SpaceId, name: &str, args: Value) -> Value {
    let response = tool(deploy, id, name, args).await;
    assert_eq!(response.status, 200, "{name}: {}", response.text());
    response.json()["result"].clone()
}

pub(crate) async fn start_daemon(
    backend: &pasokon::backend::cua::DockerBackend,
    state_path: &std::path::Path,
    limits: Limits,
) -> (Deploy, Arc<Hub>, RunningServer) {
    let hub = Hub::open(
        Arc::new(backend.clone()),
        Store::new(state_path.to_path_buf()),
        limits,
        Arc::new(SystemClock::new()),
    )
    .await
    .expect("open hub");
    let server = RunningServer::start(Arc::clone(&hub))
        .await
        .expect("start server");
    let deploy = Deploy {
        port: server.port(),
        operator: server.operator_token().to_string(),
        agent: server.agent_token().to_string(),
    };
    (deploy, hub, server)
}

async fn snapshot(deploy: &Deploy) -> Value {
    let response = op(
        deploy.port,
        &deploy.operator,
        "GET",
        "/v1/operator/snapshot",
        json!(null),
    )
    .await;
    assert_eq!(response.status, 200, "snapshot: {}", response.text());
    response.json()["snapshot"].clone()
}

pub(crate) async fn wait_space(deploy: &Deploy, id: SpaceId, kind: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        let snap = snapshot(deploy).await;
        if let Some(space) = snap["spaces"]
            .as_array()
            .and_then(|spaces| {
                spaces
                    .iter()
                    .find(|space| space["id"].as_str() == Some(&id.to_string()))
            })
            .cloned()
        {
            if space["status"]["kind"] == kind {
                return space;
            }
            if space["status"]["kind"] == "failed" {
                panic!("space failed: {space}");
            }
        }
        assert!(Instant::now() < deadline, "space never reached {kind}");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn form_log(client: &cua_spacesd_client::SpacesdClient) -> Vec<Value> {
    let bytes = client
        .download_vec("/tmp/cua-fixtures/form.jsonl")
        .await
        .unwrap_or_default();
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

async fn form_window(deploy: &Deploy, id: SpaceId) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let result = tool_ok(deploy, id, "list_windows", json!({})).await;
        if let Some(window) = result.as_array().and_then(|windows| {
            windows
                .iter()
                .find(|window| window["title"].as_str() == Some(FORM_TITLE))
        }) {
            return window.clone();
        }
        assert!(Instant::now() < deadline, "form window did not appear");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn wait_log<F>(client: &cua_spacesd_client::SpacesdClient, mut check: F) -> Vec<Value>
where
    F: FnMut(&[Value]) -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let log = form_log(client).await;
        if check(&log) {
            return log;
        }
        assert!(Instant::now() < deadline, "fixture log condition not met");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_agent_tools_work_on_a_real_desktop() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let created = op(
            deploy.port,
            &deploy.operator,
            "POST",
            "/v1/operator/spaces",
            json!({"name": "Live Tools", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let id = SpaceId::parse(created.json()["spaceId"].as_str().expect("space id string"))
            .expect("space id");
        wait_space(&deploy, id, "running").await;

        let raw = env.backend.connect(id).await.expect("raw connect");
        let started = raw
            .run(
                Command::new("cua-fixtures")
                    .arg("start")
                    .arg("form")
                    .timeout(Duration::from_secs(20)),
            )
            .await
            .expect("start fixture");
        assert!(
            started.success(),
            "fixture failed: {} {}",
            started.stdout_str(),
            started.stderr_str()
        );
        let form = form_window(&deploy, id).await;
        let window_id = form["windowId"].as_str().expect("windowId").to_string();

        let spaces = tool_ok(&deploy, id, "space_list", json!({})).await;
        assert_eq!(spaces["spaces"][0]["id"], id.to_string());
        let info = tool_ok(&deploy, id, "space_info", json!({})).await;
        assert_eq!(info["id"], id.to_string());

        let screen = tool_ok(&deploy, id, "get_screen_size", json!({})).await;
        assert!(screen["width"].as_f64().unwrap_or(0.0) > 0.0);
        let shot = tool_ok(&deploy, id, "screenshot", json!({})).await;
        assert_eq!(shot["mimeType"], "image/jpeg");
        assert!(!shot["image"].as_str().unwrap_or("").is_empty());
        let state = tool_ok(&deploy, id, "get_desktop_state", json!({})).await;
        assert!(state["screen"]["width"].as_f64().unwrap_or(0.0) > 0.0);
        assert!(state["windows"].as_array().is_some());

        let apps = tool_ok(&deploy, id, "list_apps", json!({})).await;
        assert!(apps.as_array().is_some());
        let tree = tool_ok(
            &deploy,
            id,
            "get_accessibility_tree",
            json!({"windowId": window_id}),
        )
        .await;
        let tree = tree["tree"].as_str().expect("tree text");
        for field in ["Name", "Notes", "Subscribe", "Color", "Submit", "Status"] {
            assert!(tree.contains(field), "tree missing {field}: {tree}");
        }

        let framed = tool_ok(
            &deploy,
            id,
            "set_window_frame",
            json!({"windowId": window_id, "x": 80, "y": 80, "width": 420, "height": 320}),
        )
        .await;
        assert!(framed["windowId"].as_str().is_some());
        let focused = tool_ok(&deploy, id, "focus_window", json!({"windowId": window_id})).await;
        assert_eq!(focused["windowId"], window_id);
        let before_log = form_log(&raw).await;
        let form = form_window(&deploy, id).await;
        let fx = form["x"].as_f64().expect("x");
        let fy = form["y"].as_f64().expect("y");
        let clicked = tool(
            &deploy,
            id,
            "click",
            json!({"x": fx + 210.0, "y": fy + 30.0, "button": "left", "count": 1}),
        )
        .await;
        assert_eq!(clicked.status, 200, "click: {}", clicked.text());
        tool_ok(&deploy, id, "type_text", json!({"text": "hello live"})).await;
        let log = wait_log(&raw, |log| {
            log.len() > before_log.len()
                && log
                    .iter()
                    .rev()
                    .any(|event| event["type"] == "entry_changed" && event["text"] == "hello live")
        })
        .await;
        assert!(
            log.iter()
                .any(|event| event["type"] == "entry_changed" && event["text"] == "hello live")
        );
        tool_ok(&deploy, id, "press_key", json!({"key": "enter"})).await;
        wait_log(&raw, |log| {
            log.iter()
                .any(|event| event["type"] == "entry_activate" && event["text"] == "hello live")
        })
        .await;

        let scrolled = tool(
            &deploy,
            id,
            "scroll",
            json!({"x": fx + 200.0, "y": fy + 150.0, "dx": 0, "dy": 2}),
        )
        .await;
        assert_eq!(scrolled.status, 200, "scroll: {}", scrolled.text());
        tool_ok(
            &deploy,
            id,
            "move_mouse",
            json!({"x": fx + 250.0, "y": fy + 250.0}),
        )
        .await;

        let before_drag = form_window(&deploy, id).await;
        let dragged = tool(
            &deploy,
            id,
            "drag",
            json!({
                "fromX": fx + 210.0,
                "fromY": fy - 12.0,
                "toX": fx + 290.0,
                "toY": fy + 68.0,
                "button": "left"
            }),
        )
        .await;
        assert_eq!(dragged.status, 200, "drag: {}", dragged.text());
        let after_drag = form_window(&deploy, id).await;
        assert_ne!(
            (before_drag["x"].as_f64(), before_drag["y"].as_f64()),
            (after_drag["x"].as_f64(), after_drag["y"].as_f64()),
            "title-bar drag must move the window"
        );

        let request_headers = http::headers(deploy.port, &deploy.agent);
        let request_body = json!({
            "space": {"id": id.to_string()},
            "agent": serde_json::from_str::<Value>(AGENT).expect("agent"),
            "args": {"reason": "live help", "timeoutSeconds": 60}
        })
        .to_string();
        let request_port = deploy.port;
        let request_task = tokio::spawn(async move {
            http::request(
                request_port,
                "POST",
                "/v1/agent/tools/request_human_takeover",
                &request_headers,
                request_body.as_bytes(),
            )
            .await
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let snap = snapshot(&deploy).await;
            if snap["spaces"][0]["lease"]["owner"] == "agent_requested_human" {
                break;
            }
            assert!(Instant::now() < deadline, "request never reached waiting");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let take = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/take"),
            json!({}),
        )
        .await;
        assert_eq!(take.status, 200, "take: {}", take.text());
        let waiting = request_task.await.expect("request task");
        assert_eq!(waiting.status, 200, "request: {}", waiting.text());
        let epoch = snapshot(&deploy).await["spaces"][0]["lease"]["epoch"]
            .as_u64()
            .expect("epoch");
        let hand_back = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            json!({"epoch": epoch, "note": "live note"}),
        )
        .await;
        assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
        let status = tool_ok(&deploy, id, "takeover_status", json!({"waitSeconds": 0})).await;
        assert_eq!(status["state"], "agent_in_control");
        assert_eq!(status["notes"], json!(["live note"]));
        let again = tool_ok(&deploy, id, "takeover_status", json!({"waitSeconds": 0})).await;
        assert_eq!(again["notes"], json!([]));

        let form = form_window(&deploy, id).await;
        let fx = form["x"].as_f64().expect("x");
        let fy = form["y"].as_f64().expect("y");
        let before_press = form_log(&raw)
            .await
            .iter()
            .filter(|event| event["type"] == "button_press" && event["button"] == 1)
            .count();
        let drag_headers = http::headers(deploy.port, &deploy.agent);
        let drag_body = json!({
            "space": {"id": id.to_string()},
            "agent": serde_json::from_str::<Value>(AGENT).expect("agent"),
            "args": {"fromX": fx + 40.0, "fromY": fy + 100.0, "toX": fx + 1040.0, "toY": fy + 100.0}
        })
        .to_string();
        let drag_port = deploy.port;
        let drag_task = tokio::spawn(async move {
            http::request(
                drag_port,
                "POST",
                "/v1/agent/tools/drag",
                &drag_headers,
                drag_body.as_bytes(),
            )
            .await
        });
        wait_log(&raw, |log| {
            log.iter()
                .filter(|event| event["type"] == "button_press" && event["button"] == 1)
                .count()
                > before_press
        })
        .await;
        let take = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/take"),
            json!({}),
        )
        .await;
        assert_eq!(take.status, 200, "take during drag: {}", take.text());
        let drag_response = drag_task.await.expect("drag task");
        assert_eq!(
            drag_response.json()["error"]["code"],
            "human_in_control",
            "{}",
            drag_response.text()
        );
        let log = wait_log(&raw, |log| {
            log.iter()
                .rev()
                .find(|event| event["type"] == "button_press" || event["type"] == "button_release")
                .is_some_and(|event| event["type"] == "button_release" && event["button"] == 1)
        })
        .await;
        assert!(
            log.iter()
                .rev()
                .find(|event| event["type"] == "button_press" || event["type"] == "button_release")
                .is_some_and(|event| event["type"] == "button_release" && event["button"] == 1)
        );
        let epoch = snapshot(&deploy).await["spaces"][0]["lease"]["epoch"]
            .as_u64()
            .expect("epoch");
        let hand_back = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            json!({"epoch": epoch, "note": ""}),
        )
        .await;
        assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());

        tool_ok(&deploy, id, "focus_window", json!({"windowId": window_id})).await;
        let before_key = form_log(&raw).await.len();
        raw.keyboard(
            None,
            pb::keyboard_request::Action::Down(pb::KeyboardDown {
                key: Some(pb::KeyInput {
                    key: Some(pb::key_input::Key::Named(pb::Key::Shift as i32)),
                }),
            }),
        )
        .await
        .expect("hold shift");
        wait_log(&raw, |log| {
            log.len() > before_key
                && log.iter().skip(before_key).any(|event| {
                    event["type"] == "key_press"
                        && event["key"].as_str().unwrap_or("").contains("Shift")
                })
        })
        .await;

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        wait_space(&deploy, id, "running").await;
        let before_click = form_log(&raw).await.len();
        let clicked = tool(
            &deploy,
            id,
            "click",
            json!({"x": fx + 200.0, "y": fy + 150.0}),
        )
        .await;
        assert_eq!(clicked.status, 200, "new daemon click: {}", clicked.text());
        wait_log(&raw, |log| {
            log.iter().skip(before_click).any(|event| {
                event["type"] == "key_release"
                    && event["key"].as_str().unwrap_or("").contains("Shift")
            })
        })
        .await;
        let launched = tool_ok(
            &deploy,
            id,
            "launch_app",
            json!({"name": "chromium", "args": ["about:blank"]}),
        )
        .await;
        assert!(launched.get("pid").is_some());
        assert!(launched["windows"].is_array());

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
