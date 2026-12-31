use std::time::{Duration, Instant};

use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::http;
use crate::setup;
use crate::tools::{self, Deploy, start_daemon, tool_ok, wait_space};

async fn create_space(deploy: &Deploy, name: &str) -> SpaceId {
    let created = tools::op(
        deploy.port,
        &deploy.operator,
        "POST",
        "/v1/operator/spaces",
        json!({"name": name, "workspace": null}),
    )
    .await;
    assert_eq!(created.status, 200, "create: {}", created.text());
    let value = created.json();
    SpaceId::parse(value["spaceId"].as_str().expect("spaceId")).expect("space id")
}

fn stdout(result: &Value) -> String {
    result["stdout"].as_str().unwrap_or("").to_string()
}

async fn exec(deploy: &Deploy, id: SpaceId, command: &str) -> Value {
    tool_ok(deploy, id, "exec", json!({"command": command})).await
}

async fn wait_no_sleep(deploy: &Deploy, id: SpaceId) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let result = exec(deploy, id, "ps -eo pid,args").await;
        let text = stdout(&result);
        if !text.lines().any(|line| line.contains("sleep 300")) {
            return;
        }
        assert!(Instant::now() < deadline, "sleep lived on: {text}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_commands_run_and_die_with_the_call() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let id = create_space(&deploy, "Live Commands").await;
        wait_space(&deploy, id, "running").await;

        let id_result = exec(&deploy, id, "id").await;
        assert_eq!(id_result["exitCode"], 0, "{id_result}");
        let id_text = stdout(&id_result).trim().to_string();
        eprintln!("live commands id: {id_text}");
        assert!(id_text.contains("uid="));

        let display_result = exec(&deploy, id, r#"printf %s "$DISPLAY""#).await;
        assert_eq!(display_result["exitCode"], 0, "{display_result}");
        let display = stdout(&display_result).trim().to_string();
        eprintln!("live commands DISPLAY: {display}");
        assert!(!display.is_empty(), "$DISPLAY is empty");

        let pwd_result = exec(&deploy, id, "pwd").await;
        assert_eq!(pwd_result["exitCode"], 0, "{pwd_result}");
        let pwd = stdout(&pwd_result).trim().to_string();
        eprintln!("live commands default folder: {pwd}");
        assert_eq!(pwd, "/home/cua");

        let payload = json!({
            "space": {"id": id.to_string()},
            "agent": serde_json::from_str::<Value>(tools::AGENT).expect("agent"),
            "args": {"command": "sleep 300", "timeoutSeconds": 600}
        })
        .to_string();
        let headers = http::headers(deploy.port, &deploy.agent);
        let port = deploy.port;
        let sleeping = tokio::spawn(async move {
            http::request(
                port,
                "POST",
                "/v1/agent/tools/exec",
                &headers,
                payload.as_bytes(),
            )
            .await
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let probe = exec(&deploy, id, "pgrep -x sleep").await;
            if probe["exitCode"] == 0 && !stdout(&probe).trim().is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "sleep never started");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let started = Instant::now();
        let take = tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/take"),
            json!({}),
        )
        .await;
        assert_eq!(take.status, 200, "take: {}", take.text());
        assert!(started.elapsed() < Duration::from_millis(500), "take took {:?}", started.elapsed());
        let response = sleeping.await.expect("exec task");
        assert_eq!(response.status, 409, "exec: {}", response.text());
        assert_eq!(response.json()["error"]["code"], "human_in_control");
        let epoch = tools::op(
            deploy.port,
            &deploy.operator,
            "GET",
            "/v1/operator/snapshot",
            json!(null),
        )
        .await
        .json()["snapshot"]["spaces"][0]["lease"]["epoch"]
            .as_u64()
            .expect("epoch");
        let hand_back = tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            json!({"epoch": epoch, "note": ""}),
        )
        .await;
        assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
        wait_no_sleep(&deploy, id).await;

        let marker = "/tmp/pasokon-setsid-alive";
        let setsid = exec(
            &deploy,
            id,
            "setsid sh -c 'sleep 1; touch /tmp/pasokon-setsid-alive' >/dev/null 2>&1 & echo started",
        )
        .await;
        assert_eq!(setsid["exitCode"], 0, "{setsid}");
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let probe = exec(&deploy, id, &format!("test -f {marker}")).await;
            if probe["exitCode"] == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "setsid process did not live on");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let removed = exec(&deploy, id, &format!("rm -f {marker}")).await;
        assert_eq!(removed["exitCode"], 0, "{removed}");

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
