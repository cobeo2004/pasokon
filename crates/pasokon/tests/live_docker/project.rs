use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use futures_util::FutureExt as _;
use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Hub, RunningServer, Store, SystemClock};
use pasokon_core::{Binding, Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::example_server::support::{Server, output_text};
use crate::setup;
use crate::tools::{AGENT, Deploy, op, start_daemon, tool_ok, wait_space};

fn host_sha(path: &Path) -> String {
    for (program, args) in [("shasum", vec!["-a", "256"]), ("sha256sum", Vec::new())] {
        if let Ok(output) = Command::new(program).args(&args).arg(path).output()
            && output.status.success()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some(token) = text.split_whitespace().next() {
                return token.to_string();
            }
        }
    }
    panic!("no sha256 tool on this host");
}

async fn guest_sha(deploy: &Deploy, id: SpaceId, path: &str) -> String {
    let command = format!("sha256sum '{path}'");
    let result = tool_ok(deploy, id, "exec", json!({"command": command})).await;
    assert_eq!(result["exitCode"], 0, "{result}");
    result["stdout"]
        .as_str()
        .unwrap_or("")
        .split_whitespace()
        .next()
        .expect("sha line")
        .to_string()
}

async fn create_bound(deploy: &Deploy, workspace: &Path, workspace_id: &str) -> SpaceId {
    let created = op(
        deploy.port,
        &deploy.operator,
        "POST",
        "/v1/operator/spaces",
        json!({
            "name": "Live Project",
            "workspace": {
                "id": workspace_id,
                "name": "Live Project",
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

fn write_random_file(path: &Path, len: usize) {
    use std::io::Write as _;
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut buffer = vec![0u8; 64 * 1024];
    let file = std::fs::File::create(path).expect("create random file");
    let mut writer = std::io::BufWriter::new(file);
    let mut left = len;
    while left > 0 {
        for byte in &mut buffer {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *byte = (state & 0xff) as u8;
        }
        let take = left.min(buffer.len());
        writer.write_all(&buffer[..take]).expect("write random");
        left -= take;
    }
    writer.flush().expect("flush random");
}

async fn exec(deploy: &Deploy, id: SpaceId, command: &str) -> Value {
    tool_ok(deploy, id, "exec", json!({"command": command})).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_project_sync_copies_sample_project_and_take_control_cancels() {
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
        let id = create_bound(&deploy, &workspace, "live-project").await;
        wait_space(&deploy, id, "running").await;

        write_file(&workspace.join("README.md"), b"# sample project\n");
        write_file(&workspace.join("src/a.txt"), b"alpha\n");
        write_file(&workspace.join(".env"), b"SECRET_TOKEN=wrong\n");
        write_file(&workspace.join(".env.local"), b"LOCAL_SECRET=wrong\n");
        write_file(&workspace.join(".git/HEAD"), b"ref: refs/heads/main\n");
        write_file(&workspace.join("node_modules/pkg/index.js"), b"module.exports = 1;\n");

        let result = tool_ok(&deploy, id, "project_sync", json!({})).await;
        assert_eq!(result["path"], json!("/workspace"));
        assert_eq!(result["files"], json!(2));
        assert_eq!(result["changed"], json!(2));
        assert_eq!(result["removed"], json!(0));
        assert_eq!(result["skippedSecrets"], json!([".env", ".env.local"]));
        assert_eq!(result["skippedLinks"], json!(0));

        for rel in ["README.md", "src/a.txt"] {
            assert_eq!(
                guest_sha(&deploy, id, &format!("/workspace/{rel}")).await,
                host_sha(&workspace.join(rel)),
                "{rel}"
            );
        }
        let absent = exec(
            &deploy,
            id,
            "for p in .env .env.local .git node_modules; do test ! -e \"/workspace/$p\" || echo \"present:$p\"; done",
        )
        .await;
        assert_eq!(absent["stdout"], json!(""), "{absent}");
        let found = exec(
            &deploy,
            id,
            "sudo -n find / -xdev \\( -name .env -o -name '.env.*' -o -name 'key.pem' \\) -print 2>/dev/null",
        )
        .await;
        assert_eq!(found["exitCode"], 0, "{found}");
        assert_eq!(found["stdout"], json!(""), ".env reached the computer: {found}");

        let listing = "find /workspace -path /workspace/.pasokon -prune -o -printf '%p|%y|%s|%T@\\n' | sort";
        let before = exec(&deploy, id, listing).await["stdout"].clone();
        let second = tool_ok(&deploy, id, "project_sync", json!({})).await;
        assert_eq!(second["changed"], json!(0), "{second}");
        assert_eq!(second["removed"], json!(0), "{second}");
        assert_eq!(second["files"], json!(2));
        let after = exec(&deploy, id, listing).await["stdout"].clone();
        assert_eq!(before, after, "second sync changed the project files");

        write_file(&workspace.join("README.md"), b"# changed\n");
        let third = tool_ok(&deploy, id, "project_sync", json!({})).await;
        assert_eq!(third["changed"], json!(1), "{third}");
        assert_eq!(third["removed"], json!(0));
        assert_eq!(
            guest_sha(&deploy, id, "/workspace/README.md").await,
            host_sha(&workspace.join("README.md"))
        );
        assert_eq!(
            guest_sha(&deploy, id, "/workspace/src/a.txt").await,
            host_sha(&workspace.join("src/a.txt"))
        );

        write_random_file(&workspace.join("big.bin"), 60 * 1024 * 1024);
        let client = env.backend.connect(id).await.expect("direct client");
        let warm = client
            .run(cua_spacesd_client::Command::new("true"))
            .await
            .expect("warm client");
        assert!(warm.success());
        let payload = json!({
            "space": {"id": id.to_string()},
            "agent": serde_json::from_str::<Value>(AGENT).expect("agent"),
            "args": {}
        })
        .to_string();
        let headers = crate::http::headers(deploy.port, &deploy.agent);
        let port = deploy.port;
        let sync_task = tokio::spawn(async move {
            crate::http::request(
                port,
                "POST",
                "/v1/agent/tools/project_sync",
                &headers,
                payload.as_bytes(),
            )
            .await
        });
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            let stage = client
                .run(cua_spacesd_client::Command::new("sh").arg("-c").arg(
                    "find /workspace/.pasokon -maxdepth 1 -name 'stage-*' -print 2>/dev/null",
                ))
                .await
                .expect("poll stage");
            if !stage.stdout_str().trim().is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "sync stage never appeared");
            tokio::time::sleep(Duration::from_millis(10)).await;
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
        let response = sync_task.await.expect("sync task");
        assert_eq!(response.status, 409, "body: {}", response.text());
        assert_eq!(response.json()["error"]["code"], json!("human_in_control"));
        let committed = client
            .run(
                cua_spacesd_client::Command::new("sh")
                    .arg("-c")
                    .arg("test ! -e /workspace/big.bin"),
            )
            .await
            .expect("check big");
        assert!(committed.success(), "cancelled sync committed big.bin");
        let cleanup_deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let stage = client
                .run(cua_spacesd_client::Command::new("sh").arg("-c").arg(
                    "find /workspace/.pasokon -maxdepth 1 -name 'stage-*' -print 2>/dev/null",
                ))
                .await
                .expect("poll cleanup");
            if stage.stdout_str().trim().is_empty() {
                break;
            }
            assert!(Instant::now() < cleanup_deadline, "stage was not cleaned up");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_project_sync_through_example_caddy_arrives_whole() {
    let server = Server::new();
    let body = std::panic::AssertUnwindSafe(caddy_body(&server))
        .catch_unwind()
        .await;
    let cleanup = server.cleanup_and_verify().await;
    match body {
        Ok(()) => {
            if let Err(error) = cleanup {
                panic!("example server cleanup failed: {error}");
            }
        }
        Err(payload) => {
            if let Err(error) = cleanup {
                eprintln!("example server cleanup also failed: {error}");
            }
            std::panic::resume_unwind(payload);
        }
    }
}

async fn caddy_body(server: &Server) {
    let up = server.run(&["up", "-d", "--wait"], "compose up").await;
    assert!(
        up.status.success(),
        "compose up failed: {}",
        output_text(&up)
    );
    let http_port = server.caddy_port(8080).await;
    let url = format!("http://127.0.0.1:{http_port}");

    let temp = TempDir::new().expect("temp");
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let workspace = std::fs::canonicalize(&workspace).expect("canonical");
    let size = 90 * 1024 * 1024;
    write_random_file(&workspace.join("big.bin"), size);
    let wanted = host_sha(&workspace.join("big.bin"));

    let fake = FakeBackend::new(65_536, 0);
    let hub = Hub::open(
        std::sync::Arc::new(fake) as std::sync::Arc<dyn SpaceBackend>,
        Store::new(temp.path().join("state.json")),
        Limits::default(),
        std::sync::Arc::new(SystemClock::new()),
    )
    .await
    .expect("open hub");
    let daemon = RunningServer::start(std::sync::Arc::clone(&hub))
        .await
        .expect("start daemon");
    let deploy = Deploy {
        port: daemon.port(),
        operator: daemon.operator_token().to_string(),
        agent: daemon.agent_token().to_string(),
    };
    let binding = Binding {
        workspace_id: "example-sync-90mb".to_string(),
        name: "Example Sync".to_string(),
        path: workspace.to_string_lossy().into_owned(),
    };
    let id = hub
        .create_remote("Example Sync", Some(binding), &url, server.token())
        .await
        .expect("create remote");
    let started = Instant::now();
    let result = tool_ok(&deploy, id, "project_sync", json!({})).await;
    let elapsed = started.elapsed();
    eprintln!(
        "project sync of 90 MB through the example server Caddy: {:.2} s",
        elapsed.as_secs_f64()
    );
    assert_eq!(result["files"], json!(1), "{result}");
    assert_eq!(result["bytes"], json!(size), "{result}");
    assert_eq!(result["changed"], json!(1), "{result}");
    assert_eq!(
        guest_sha(&deploy, id, "/workspace/big.bin").await,
        wanted,
        "the 90 MB file did not arrive whole"
    );
    let deleted = op(
        deploy.port,
        &deploy.operator,
        "POST",
        &format!("/v1/operator/spaces/{id}/run"),
        json!({"op": "delete"}),
    )
    .await;
    assert_eq!(deleted.status, 200, "delete: {}", deleted.text());
    let deadline = Instant::now() + Duration::from_secs(10);
    while hub.snapshot().spaces.iter().any(|view| view.id == id) {
        assert!(Instant::now() < deadline, "remote record remained");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    daemon.stop();
    daemon.wait().await;
}
