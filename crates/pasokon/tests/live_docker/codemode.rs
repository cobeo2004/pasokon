use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use pasokon::backend::SpaceBackend;
use pasokon_core::{Limits, SpaceId};
use serde_json::json;
use tempfile::TempDir;

use crate::browser::server::upload_and_start_server;
use crate::setup;
use crate::tools::{self, start_daemon, wait_space};

fn write_info(home: &Path, port: u16, token: &str) {
    let dir = home
        .join("Library")
        .join("Application Support")
        .join("pasokon");
    std::fs::create_dir_all(&dir).expect("data dir");
    let permissions = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(&dir, permissions).expect("data dir mode");
    let text = json!({
        "port": port,
        "pid": std::process::id(),
        "version": "0.1.0",
        "protocol": 1,
        "token": token,
    })
    .to_string();
    let path = dir.join("daemon.json");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut file = options.open(&path).expect("daemon.json");
    let permissions = std::fs::Permissions::from_mode(0o600);
    file.set_permissions(permissions).expect("daemon.json mode");
    file.write_all(text.as_bytes()).expect("write daemon.json");
    file.flush().expect("flush daemon.json");
}

async fn run(home: &Path, cwd: &Path, args: &[&str]) -> Output {
    let home = home.to_path_buf();
    let cwd = cwd.to_path_buf();
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
    tokio::task::spawn_blocking(move || {
        Command::new(env!("CARGO_BIN_EXE_pasokon"))
            .env_clear()
            .env("HOME", &home)
            .current_dir(&cwd)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("run pasokon")
    })
    .await
    .expect("join run")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_run_script_opens_page_reads_state_attaches_screenshot_returns_title() {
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
            json!({"name": "Live Code Mode", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let id =
            SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("space id");
        wait_space(&deploy, id, "running").await;
        let raw = env.backend.connect(id).await.expect("connect desktop");
        upload_and_start_server(&raw).await;

        let home = temp.path().join("home");
        std::fs::create_dir_all(&home).expect("home");
        write_info(&home, deploy.port, &deploy.agent);
        let space = id.to_string();
        let out_dir = temp.path().join("out");
        std::fs::create_dir_all(&out_dir).expect("out dir");
        let script = "await pasokon.browserOpen({ url: 'http://127.0.0.1:18765/' });\nconst state = await pasokon.browserState();\nconst shot = await pasokon.screenshot();\nawait pasokon.attachImage(shot);\nreturn state.page.title;";
        let output = run(
            &home,
            temp.path(),
            &[
                "--space",
                &space,
                "run",
                "-e",
                script,
                "--timeout",
                "90",
                "--out-dir",
                out_dir.to_str().expect("out dir"),
                "--json",
            ],
        )
        .await;
        assert_eq!(
            output.status.code(),
            Some(0),
            "stderr: {}\nstdout: {}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(output.stderr.is_empty());
        let report: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("report JSON");
        assert_eq!(report["ok"], json!(true), "{report}");
        assert_eq!(report["result"], json!("Page One"), "{report}");
        assert_eq!(report["callsMade"], json!(4), "{report}");
        let images = report["images"].as_array().expect("images");
        assert_eq!(images.len(), 1, "{report}");
        let path = out_dir.join("pasokon-1.jpg");
        assert_eq!(images[0]["path"], json!(path.to_string_lossy()));
        assert_eq!(images[0]["mimeType"], json!("image/jpeg"));
        let bytes = std::fs::read(&path).expect("saved picture");
        assert_eq!(&bytes[..3], &[0xff, 0xd8, 0xff], "saved JPEG");

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
