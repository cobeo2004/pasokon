use std::time::{Duration, Instant};

use cua_spacesd_client::Command;
use pasokon::backend::SpaceBackend;
use pasokon::backend::cua::connect_docker;
use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::setup;
use crate::tools::{Deploy, op, start_daemon, wait_space};

async fn logs_body(deploy: &Deploy, id: SpaceId) -> Value {
    let response = op(
        deploy.port,
        &deploy.operator,
        "GET",
        &format!("/v1/operator/spaces/{id}/logs"),
        json!(null),
    )
    .await;
    assert_eq!(response.status, 200, "logs status");
    let body = response.json();
    assert!(body["lines"].is_array(), "lines must be an array");
    assert!(body["truncated"].is_boolean(), "truncated must be a bool");
    body
}

fn lines_of(body: &Value) -> Vec<String> {
    body["lines"]
        .as_array()
        .expect("lines array")
        .iter()
        .map(|line| line.as_str().expect("string line").to_string())
        .collect()
}

fn assert_no_secrets(lines: &[String], token: &str, marker: &str) {
    assert!(!token.is_empty(), "container token must be present");
    for line in lines {
        assert!(
            !line.contains(token),
            "a log line contained the container token"
        );
        assert!(!line.contains(marker), "a log line contained the marker");
    }
}

async fn container_token(id: SpaceId) -> String {
    let docker = connect_docker().await.expect("connect Docker");
    let inspected = docker
        .inspect_container(&id.container_name(), None)
        .await
        .expect("inspect container");
    let env = inspected
        .config
        .and_then(|config| config.env)
        .unwrap_or_default();
    env.into_iter()
        .find_map(|entry| entry.strip_prefix("CUA_ENV_TOKEN=").map(str::to_string))
        .expect("container CUA_ENV_TOKEN")
}

async fn wait_new_spawned(deploy: &Deploy, id: SpaceId, before: usize) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let lines = lines_of(&logs_body(deploy, id).await);
        let count = lines
            .iter()
            .filter(|line| line.contains("spawned: 'desktop'"))
            .count();
        if count > before {
            return;
        }
        assert!(Instant::now() < deadline, "no new spawned desktop line");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_logs_show_supervisord_keep_secrets_out_and_answer_in_any_power_state() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, _hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let created = op(
            deploy.port,
            &deploy.operator,
            "POST",
            "/v1/operator/spaces",
            json!({"name": "Live Logs", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create status");
        let id = SpaceId::parse(created.json()["spaceId"].as_str().expect("space id"))
            .expect("space id text");
        wait_space(&deploy, id, "running").await;

        let marker = format!("LOG-MARKER-{}", crate::contract::random_space_id());
        let token = container_token(id).await;

        let running = lines_of(&logs_body(&deploy, id).await);
        assert!(!running.is_empty(), "running logs must have lines");
        assert!(
            running
                .iter()
                .any(|line| line.contains("supervisord started")),
            "running logs must show supervisord started"
        );
        assert_no_secrets(&running, &token, &marker);

        let raw = env.backend.connect(id).await.expect("raw connect");
        let printed = raw
            .run(
                Command::new("sh")
                    .arg("-c")
                    .arg(format!(
                        "printf '%s\\n' '{marker}'; printf '%s\\n' '{marker}' >&2"
                    ))
                    .timeout(Duration::from_secs(10)),
            )
            .await
            .expect("print marker command");
        assert!(printed.success(), "marker command must succeed");
        raw.set_clipboard(&marker)
            .await
            .expect("set clipboard marker");
        let after_marker = lines_of(&logs_body(&deploy, id).await);
        assert_no_secrets(&after_marker, &token, &marker);

        let before = running
            .iter()
            .filter(|line| line.contains("spawned: 'desktop'"))
            .count();
        let killed = raw
            .run(
                Command::new("pkill")
                    .arg("-9")
                    .arg("-x")
                    .arg("Xvfb")
                    .timeout(Duration::from_secs(10)),
            )
            .await
            .expect("kill Xvfb command");
        assert!(killed.success(), "pkill must find Xvfb");
        wait_new_spawned(&deploy, id, before).await;
        let after_kill = lines_of(&logs_body(&deploy, id).await);
        assert_no_secrets(&after_kill, &token, &marker);

        let paused = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/run"),
            json!({"op": "suspend"}),
        )
        .await;
        assert_eq!(paused.status, 200, "pause status");
        wait_space(&deploy, id, "suspended").await;
        let paused_lines = lines_of(&logs_body(&deploy, id).await);
        assert!(!paused_lines.is_empty(), "paused logs must answer");
        assert_no_secrets(&paused_lines, &token, &marker);

        let stopped = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/run"),
            json!({"op": "stop"}),
        )
        .await;
        assert_eq!(stopped.status, 200, "stop status");
        wait_space(&deploy, id, "stopped").await;
        let stopped_lines = lines_of(&logs_body(&deploy, id).await);
        assert!(!stopped_lines.is_empty(), "stopped logs must answer");
        assert_no_secrets(&stopped_lines, &token, &marker);

        env.backend.delete(id).await.expect("delete desktop");
        drop(server);
    })
    .await;
}
