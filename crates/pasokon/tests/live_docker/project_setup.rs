use std::path::Path;
use std::time::{Duration, Instant};

use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::setup;
use crate::tools::{Deploy, op, start_daemon, tool_ok, wait_space};

async fn create_bound(deploy: &Deploy, workspace: &Path, workspace_id: &str) -> SpaceId {
    let created = op(
        deploy.port,
        &deploy.operator,
        "POST",
        "/v1/operator/spaces",
        json!({
            "name": "Live Project Setup",
            "workspace": {
                "id": workspace_id,
                "name": "Live Project Setup",
                "path": workspace.to_string_lossy(),
            }
        }),
    )
    .await;
    assert_eq!(created.status, 200, "create: {}", created.text());
    SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("space id")
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(path, bytes).expect("write file");
}

async fn exec(deploy: &Deploy, id: SpaceId, command: &str) -> Value {
    tool_ok(deploy, id, "exec", json!({"command": command})).await
}

async fn project_of(deploy: &Deploy, id: SpaceId) -> Value {
    let response = op(
        deploy.port,
        &deploy.operator,
        "GET",
        "/v1/operator/snapshot",
        json!(null),
    )
    .await;
    assert_eq!(response.status, 200, "snapshot: {}", response.text());
    response.json()["snapshot"]["spaces"]
        .as_array()
        .and_then(|spaces| {
            spaces
                .iter()
                .find(|space| space["id"].as_str() == Some(&id.to_string()))
        })
        .map(|space| space["project"].clone())
        .unwrap_or(Value::Null)
}

async fn wait_project(
    deploy: &Deploy,
    id: SpaceId,
    what: &str,
    check: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let project = project_of(deploy, id).await;
        if check(&project) {
            return project;
        }
        assert!(
            Instant::now() < deadline,
            "project never reached {what}: {project}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn answers(deploy: &Deploy, id: SpaceId, url: &str) -> bool {
    let command = format!(
        "python3 -c \"import urllib.request; print(urllib.request.urlopen('{url}', timeout=3).status)\""
    );
    let result = exec(deploy, id, &command).await;
    result["exitCode"] == json!(0) && result["stdout"].as_str().unwrap_or("").trim() == "200"
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_project_setup_starts_a_python_server_and_stops_it() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp");
        let state_path = temp.path().join("state.json");
        let workspace = temp.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        let workspace = std::fs::canonicalize(&workspace).expect("canonical");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let id = create_bound(&deploy, &workspace, "live-project-setup").await;
        wait_space(&deploy, id, "running").await;

        let port = 8123;
        write_file(
            &workspace.join("index.html"),
            b"<h1>hello live project</h1>\n",
        );
        write_file(
            &workspace.join(".pasokon.json"),
            serde_json::to_vec(&json!({
                "setup": [
                    "echo one > setup.txt",
                    "python3 -c \"print('built')\" > built.txt"
                ],
                "start": format!("python3 -m http.server {port} --bind 127.0.0.1"),
                "readyUrl": format!("http://127.0.0.1:{port}/"),
                "previewPort": port,
                "credentials": ["API_TOKEN"]
            }))
            .expect("manifest")
            .as_slice(),
        );

        let setup_result = tool_ok(&deploy, id, "project_setup", json!({})).await;
        assert_eq!(setup_result["ok"], json!(true), "{setup_result}");
        assert_eq!(setup_result["failed"], json!(null));
        assert_eq!(setup_result["sync"]["path"], json!("/workspace"));
        assert_eq!(setup_result["sync"]["files"], json!(2), "{setup_result}");
        let commands = setup_result["commands"].as_array().expect("commands");
        assert_eq!(commands.len(), 2, "{setup_result}");
        for command in commands {
            assert_eq!(command["exitCode"], json!(0), "{command}");
            assert_eq!(command["timedOut"], json!(false));
        }
        assert_eq!(setup_result["server"]["state"], json!("running"));
        assert_eq!(
            setup_result["server"]["url"],
            json!(format!("http://127.0.0.1:{port}/"))
        );
        assert_eq!(setup_result["output"], json!(null));
        assert_eq!(setup_result["truncated"], json!(false));
        assert_eq!(setup_result["missingCredentials"], json!(["API_TOKEN"]));
        assert!(answers(&deploy, id, &format!("http://127.0.0.1:{port}/")).await);
        let one = exec(&deploy, id, "cat /workspace/setup.txt").await;
        assert_eq!(one["stdout"], json!("one\n"), "{one}");
        let built = exec(&deploy, id, "cat /workspace/built.txt").await;
        assert_eq!(built["stdout"], json!("built\n"), "{built}");

        let status = tool_ok(&deploy, id, "project_status", json!({})).await;
        assert_eq!(status["manifest"], json!("ok"), "{status}");
        assert_eq!(status["details"], json!([]));
        assert_eq!(status["previewPort"], json!(port));
        assert_eq!(status["server"]["state"], json!("running"));
        assert_eq!(
            status["server"]["url"],
            json!(format!("http://127.0.0.1:{port}/"))
        );
        assert_eq!(status["truncated"], json!(false));

        let second = tool_ok(&deploy, id, "project_setup", json!({})).await;
        assert_eq!(second["ok"], json!(true), "{second}");
        assert_eq!(second["server"]["state"], json!("running"));
        assert!(answers(&deploy, id, &format!("http://127.0.0.1:{port}/")).await);
        let status = tool_ok(&deploy, id, "project_status", json!({})).await;
        assert_eq!(status["server"]["state"], json!("running"), "{status}");

        let stopped = tool_ok(&deploy, id, "project_stop", json!({})).await;
        assert_eq!(stopped["stopped"], json!(true), "{stopped}");
        assert!(
            !answers(&deploy, id, &format!("http://127.0.0.1:{port}/")).await,
            "the server still answers after project_stop"
        );

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_project_routes_sync_setup_kill_start_and_stop() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp");
        let state_path = temp.path().join("state.json");
        let workspace = temp.path().join("workspace-routes");
        std::fs::create_dir_all(&workspace).expect("workspace");
        let workspace = std::fs::canonicalize(&workspace).expect("canonical");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let workspace_id = "live-project-routes";
        let id = create_bound(&deploy, &workspace, workspace_id).await;
        wait_space(&deploy, id, "running").await;

        let port = 8124;
        write_file(
            &workspace.join("index.html"),
            b"<h1>hello live project routes</h1>\n",
        );
        write_file(
            &workspace.join(".pasokon.json"),
            serde_json::to_vec(&json!({
                "setup": ["echo ready > setup.txt"],
                "start": format!("python3 -m http.server {port} --bind 127.0.0.1"),
                "readyUrl": format!("http://127.0.0.1:{port}/"),
                "previewPort": port
            }))
            .expect("manifest")
            .as_slice(),
        );
        let workspace_value = json!({
            "id": workspace_id,
            "name": "Live Project Setup",
            "path": workspace.to_string_lossy(),
        });
        let target = format!("/v1/operator/spaces/{id}/project/run");
        let sync = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &target,
            json!({"op": "sync", "workspace": workspace_value}),
        )
        .await;
        assert_eq!(sync.status, 200, "sync: {}", sync.text());
        wait_project(&deploy, id, "synced", |project| {
            project["synced"]["workspace"]["id"] == json!(workspace_id) && project["job"].is_null()
        })
        .await;

        let setup_run = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &target,
            json!({"op": "setup", "workspace": workspace_value}),
        )
        .await;
        assert_eq!(setup_run.status, 200, "setup: {}", setup_run.text());
        let ready = wait_project(&deploy, id, "ready", |project| {
            project["job"].is_null()
                && project["ready"] == json!(true)
                && project["server"]["state"] == json!("running")
        })
        .await;
        assert_eq!(ready["failure"], json!(null), "{ready}");
        assert_eq!(
            ready["server"]["url"],
            json!(format!("http://127.0.0.1:{port}/")),
            "{ready}"
        );
        assert!(answers(&deploy, id, &format!("http://127.0.0.1:{port}/")).await);

        exec(&deploy, id, "pkill -f 'http.server' || true").await;
        let exited = wait_project(&deploy, id, "exited", |project| {
            project["server"]["state"] == json!("exited")
        })
        .await;
        assert_eq!(exited["failure"], json!(null), "{exited}");

        let start = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &target,
            json!({"op": "start", "workspace": null}),
        )
        .await;
        assert_eq!(start.status, 200, "start: {}", start.text());
        let running = wait_project(&deploy, id, "running again", |project| {
            project["job"].is_null()
                && project["server"]["state"] == json!("running")
                && project["server"]["url"] == json!(format!("http://127.0.0.1:{port}/"))
        })
        .await;
        assert_eq!(running["failure"], json!(null), "{running}");
        assert!(answers(&deploy, id, &format!("http://127.0.0.1:{port}/")).await);

        let stop = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &target,
            json!({"op": "stop", "workspace": null}),
        )
        .await;
        assert_eq!(stop.status, 200, "stop: {}", stop.text());
        wait_project(&deploy, id, "stopped", |project| {
            project["server"].is_null() || project["server"]["state"] == json!("exited")
        })
        .await;
        assert!(
            !answers(&deploy, id, &format!("http://127.0.0.1:{port}/")).await,
            "the server still answers after stop"
        );

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
