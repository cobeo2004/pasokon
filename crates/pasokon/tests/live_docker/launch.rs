use std::time::{Duration, Instant};

use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::setup;
use crate::tools::{self, start_daemon, tool_ok, wait_space};

fn terminal_name(apps: &Value) -> String {
    let entries = apps.as_array().expect("apps array");
    let by_path = entries.iter().find(|app| {
        app["launchPath"]
            .as_str()
            .is_some_and(|path| path.contains("TerminalEmulator"))
    });
    let exact = entries.iter().find(|app| {
        app["name"]
            .as_str()
            .is_some_and(|name| name == "Terminal Emulator")
    });
    let contains = entries.iter().find(|app| {
        app["name"].as_str().is_some_and(|name| {
            let lower = name.to_ascii_lowercase();
            lower.contains("terminal") && !lower.contains("settings")
        })
    });
    let terminal = by_path
        .or(exact)
        .or(contains)
        .unwrap_or_else(|| panic!("no terminal app in {apps}"));
    terminal["name"]
        .as_str()
        .expect("terminal name")
        .to_string()
}

fn focused_windows(launch: &Value) -> Vec<&Value> {
    launch["windows"]
        .as_array()
        .map(|windows| {
            windows
                .iter()
                .filter(|window| window["focused"] == true)
                .collect()
        })
        .unwrap_or_default()
}

async fn wait_number(deploy: &tools::Deploy, id: SpaceId, path: &str) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let response = tools::tool(deploy, id, "fs_read", json!({"path": path})).await;
        if response.status == 200 {
            let content = response.json()["result"]["content"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if let Ok(number) = content.trim().parse::<u64>() {
                return number;
            }
            assert!(
                Instant::now() < deadline,
                "{path} never held a number within 10 s: {content:?}"
            );
        } else {
            assert!(
                Instant::now() < deadline,
                "{path} never appeared within 10 s: {}",
                response.text()
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn launched_terminal_focuses_each_new_window() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let created = tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            "/v1/operator/spaces",
            json!({"name": "Live Launch", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let id = SpaceId::parse(created.json()["spaceId"].as_str().expect("space id"))
            .expect("space id");
        wait_space(&deploy, id, "running").await;

        let apps = tool_ok(&deploy, id, "list_apps", json!({})).await;
        let name = terminal_name(&apps);
        assert_eq!(name, "Terminal Emulator");

        let first = tool_ok(&deploy, id, "launch_app", json!({"name": name})).await;
        let first_focused = focused_windows(&first);
        assert_eq!(
            first_focused.len(),
            1,
            "first launch must have exactly one focused window: {first}"
        );
        let first_id = first_focused[0]["windowId"]
            .as_str()
            .expect("first focused window id")
            .to_string();
        tool_ok(
            &deploy,
            id,
            "type_text",
            json!({"text": "echo $$ > /home/cua/first.txt"}),
        )
        .await;
        tool_ok(&deploy, id, "press_key", json!({"key": "enter"})).await;
        let first_number = wait_number(&deploy, id, "/home/cua/first.txt").await;

        let second = tool_ok(&deploy, id, "launch_app", json!({"name": name})).await;
        let second_focused = focused_windows(&second);
        assert_eq!(
            second_focused.len(),
            1,
            "second launch must have exactly one focused window: {second}"
        );
        let second_id = second_focused[0]["windowId"]
            .as_str()
            .expect("second focused window id")
            .to_string();
        assert_ne!(
            second_id, first_id,
            "the second launch focused the old window"
        );
        tool_ok(
            &deploy,
            id,
            "type_text",
            json!({"text": "echo $$ > /home/cua/second.txt"}),
        )
        .await;
        tool_ok(&deploy, id, "press_key", json!({"key": "enter"})).await;
        let second_number = wait_number(&deploy, id, "/home/cua/second.txt").await;
        assert_ne!(second_number, first_number);

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
