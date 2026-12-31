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

mod browser;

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

async fn run(home: &Path, cwd: &Path, args: &[&str], stdin: Option<&[u8]>) -> Output {
    let home = home.to_path_buf();
    let cwd = cwd.to_path_buf();
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
    let stdin = stdin.map(|bytes| bytes.to_vec());
    tokio::task::spawn_blocking(move || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pasokon"));
        command
            .env_clear()
            .env("HOME", &home)
            .current_dir(&cwd)
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if stdin.is_some() {
            command.stdin(Stdio::piped());
        } else {
            command.stdin(Stdio::null());
        }
        let mut child = command.spawn().expect("spawn pasokon");
        if let Some(bytes) = stdin
            && let Some(mut handle) = child.stdin.take()
        {
            let _ = handle.write_all(&bytes);
        }
        child.wait_with_output().expect("wait pasokon")
    })
    .await
    .expect("join run")
}

fn parse_stdout(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).expect("stdout JSON")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_cli_runs_exec_type_text_screenshot_and_files() {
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
            json!({"name": "Live CLI", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let id =
            SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("space id");
        wait_space(&deploy, id, "running").await;

        let home = temp.path().join("home");
        std::fs::create_dir_all(&home).expect("home");
        write_info(&home, deploy.port, &deploy.agent);
        let space = id.to_string();
        let cwd = temp.path();

        let output = run(&home, cwd, &["--space", &space, "exec", "echo hi"], None).await;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "hi\n");

        let output = run(
            &home,
            cwd,
            &["--space", &space, "type-text", "hello live cli"],
            None,
        )
        .await;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let shot = temp.path().join("cli-shot.jpg");
        let output = run(
            &home,
            cwd,
            &[
                "--space",
                &space,
                "screenshot",
                "--output",
                shot.to_str().expect("path"),
            ],
            None,
        )
        .await;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bytes = std::fs::read(&shot).expect("screenshot file");
        assert!(bytes.len() > 2, "screenshot is empty");
        assert_eq!(&bytes[..2], &[0xff, 0xd8], "screenshot is JPEG");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains("cli-shot.jpg"), "{text}");
        assert!(text.contains(&bytes.len().to_string()), "{text}");

        let content = "cli file content with umlaut ü and newline\n";
        let output = run(
            &home,
            cwd,
            &[
                "--space",
                &space,
                "fs-write",
                "/home/cua/pasokon-live/cli.txt",
            ],
            Some(content.as_bytes()),
        )
        .await;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = run(
            &home,
            cwd,
            &[
                "--space",
                &space,
                "fs-read",
                "/home/cua/pasokon-live/cli.txt",
            ],
            None,
        )
        .await;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, content.as_bytes());

        let raw = env.backend.connect(id).await.expect("connect desktop");
        upload_and_start_server(&raw).await;
        browser::run_browser(&home, cwd, &space).await;

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
