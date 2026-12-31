use std::time::{Duration, Instant};

use pasokon::backend::SpaceBackend;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::setup;
use crate::tools::{op, start_daemon, tool_ok, wait_space};
use crate::viewer_stream::ViewerSocket;
use crate::viewer_support::open_stream;
use pasokon_core::{Limits, SpaceId};

async fn next_agent(stream: &mut ViewerSocket) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "no agent record arrived");
        match tokio::time::timeout(left, stream.record()).await {
            Ok(Some(record)) if record.kind() == "agent" => {
                return record.header["actions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
            }
            Ok(Some(record)) if record.kind() == "frame" => {}
            Ok(Some(record)) => panic!("unexpected record: {}", record.header),
            Ok(None) | Err(_) => panic!("viewer stream ended without an agent record"),
        }
    }
}

async fn drain_agents(stream: &mut ViewerSocket, quiet: Duration) -> Vec<Value> {
    let mut actions = Vec::new();
    let mut deadline = Instant::now() + quiet;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return actions;
        }
        match tokio::time::timeout(left, stream.record()).await {
            Ok(Some(record)) if record.kind() == "agent" => {
                actions.extend(
                    record.header["actions"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default(),
                );
                deadline = Instant::now() + quiet;
            }
            Ok(Some(record)) if record.kind() == "frame" => {}
            Ok(Some(record)) => panic!("unexpected record: {}", record.header),
            Ok(None) | Err(_) => return actions,
        }
    }
}

async fn no_agent_within(stream: &mut ViewerSocket, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        match tokio::time::timeout(left, stream.record()).await {
            Ok(Some(record)) if record.kind() == "frame" => {}
            Ok(Some(record)) if record.kind() == "agent" => return false,
            Ok(Some(record)) => panic!("unexpected record: {}", record.header),
            Ok(None) | Err(_) => return true,
        }
    }
}

fn near(value: f64, expected: f64) {
    assert!(
        (value - expected).abs() < 1e-9,
        "{value} is not near {expected}"
    );
}

fn place(action: &Value) -> (f64, f64) {
    (
        action["x"].as_f64().expect("x"),
        action["y"].as_f64().expect("y"),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_viewer_shows_agent_pointer_actions() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, _hub, _server) =
            start_daemon(&env.backend, &temp.path().join("state.json"), limits).await;
        let created = op(
            deploy.port,
            &deploy.operator,
            "POST",
            "/v1/operator/spaces",
            json!({"name": "Live Pointer", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let id = SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("id");
        wait_space(&deploy, id, "running").await;
        let raw = env.backend.connect(id).await.expect("connect");
        let displays = raw.displays().await.expect("displays");
        let bounds = displays
            .iter()
            .find(|display| display.primary)
            .and_then(|display| display.bounds)
            .expect("primary bounds");
        let (width, height) = (bounds.width, bounds.height);

        let (mut stream, _viewer_id) =
            open_stream(deploy.port, &deploy.operator, id, "panel").await;

        let (cx, cy) = (width * 0.25, height * 0.25);
        tool_ok(&deploy, id, "click", json!({"x": cx, "y": cy})).await;
        let action = next_agent(&mut stream).await;
        assert_eq!(action.len(), 1, "{action:?}");
        assert_eq!(action[0]["kind"], "click");
        assert_eq!(action[0]["seq"], 1);
        let (x, y) = place(&action[0]);
        near(x, cx / width);
        near(y, cy / height);

        let (from_x, from_y) = (width * 0.4, height * 0.4);
        let (to_x, to_y) = (width * 0.55, height * 0.6);
        tool_ok(
            &deploy,
            id,
            "drag",
            json!({"fromX": from_x, "fromY": from_y, "toX": to_x, "toY": to_y}),
        )
        .await;
        let action = next_agent(&mut stream).await;
        assert_eq!(action.len(), 1, "{action:?}");
        assert_eq!(action[0]["kind"], "drag");
        assert_eq!(action[0]["seq"], 2);
        let (x, y) = place(&action[0]);
        near(x, from_x / width);
        near(y, from_y / height);
        near(action[0]["toX"].as_f64().expect("toX"), to_x / width);
        near(action[0]["toY"].as_f64().expect("toY"), to_y / height);

        let long_text = "live agent pointer long text ".repeat(6);
        tool_ok(&deploy, id, "type_text", json!({"text": long_text})).await;
        let typed = drain_agents(&mut stream, Duration::from_millis(400)).await;
        assert!(
            !typed.is_empty(),
            "long type_text shows at least one action"
        );
        for action in &typed {
            assert_eq!(action["kind"], "type", "{action:?}");
            let (x, y) = place(action);
            near(x, to_x / width);
            near(y, to_y / height);
        }

        tool_ok(&deploy, id, "browser_open", json!({"url": "about:blank"})).await;
        let clicked = tool_ok(&deploy, id, "browser_click", json!({"x": 20.0, "y": 30.0})).await;
        assert_eq!(clicked, json!({"x": 20.0, "y": 30.0}));
        let click_action = loop {
            let actions = next_agent(&mut stream).await;
            let mut found = None;
            for action in actions {
                if action["kind"] == "type" {
                    let (x, y) = place(&action);
                    near(x, to_x / width);
                    near(y, to_y / height);
                } else {
                    found = Some(action);
                }
            }
            if let Some(action) = found {
                break action;
            }
        };
        assert_eq!(click_action["kind"], "click");
        let (x, y) = place(&click_action);
        near(x, to_x / width);
        near(y, to_y / height);
        assert!(no_agent_within(&mut stream, Duration::from_millis(250)).await);
    })
    .await;
}
