use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pasokon::backend::SpaceBackend;
use pasokon_core::{Limits, Private, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::mpsc;

use crate::browser::server::upload_and_start_server;
use crate::setup;
use crate::tools::{self, start_daemon, wait_space};

fn write_info(home: &Path, port: u16, token: &str) {
    let dir = home
        .join("Library")
        .join("Application Support")
        .join("pasokon");
    std::fs::create_dir_all(&dir).expect("data dir");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("dir mode");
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
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
        .expect("daemon.json mode");
    file.write_all(text.as_bytes()).expect("write daemon.json");
    file.flush().expect("flush daemon.json");
}

struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: mpsc::UnboundedReceiver<String>,
    stderr: Option<std::thread::JoinHandle<()>>,
    stderr_buf: Arc<Mutex<Vec<u8>>>,
    next_id: i64,
}

impl Mcp {
    fn start(home: &Path, cwd: &Path, args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pasokon"))
            .env_clear()
            .env("HOME", home)
            .current_dir(cwd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn pasokon mcp");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout");
        let stderr = child.stderr.take().expect("stderr");
        let (sender, receiver) = mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else {
                    return;
                };
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        let stderr_buf = Arc::new(Mutex::new(Vec::new()));
        let stderr_for_thread = Arc::clone(&stderr_buf);
        let stderr = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = BufReader::new(stderr).read_to_end(&mut bytes);
            if let Ok(mut guard) = stderr_for_thread.lock() {
                guard.extend_from_slice(&bytes);
            }
        });
        Self {
            child,
            stdin,
            lines: receiver,
            stderr: Some(stderr),
            stderr_buf,
            next_id: 1,
        }
    }

    fn send(&mut self, value: &Value) {
        let mut bytes = serde_json::to_vec(value).expect("JSON");
        bytes.push(b'\n');
        let stdin = self.stdin.as_mut().expect("stdin");
        stdin.write_all(&bytes).expect("write");
        stdin.flush().expect("flush");
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }));
        self.read_until_id(id, Duration::from_secs(120)).await
    }

    async fn read_until_id(&mut self, id: i64, timeout: Duration) -> Value {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let line = match tokio::time::timeout(remaining, self.lines.recv()).await {
                Ok(Some(line)) => line,
                Ok(None) => panic!("mcp closed before id {id}"),
                Err(_) => {
                    let stderr = match self.stderr_buf.lock() {
                        Ok(guard) => String::from_utf8_lossy(&guard).into_owned(),
                        Err(_) => String::new(),
                    };
                    panic!("no response for id {id}; stderr: {stderr}");
                }
            };
            let value: Value = serde_json::from_str(&line).expect("stdout JSON");
            if value["id"].as_i64() == Some(id) {
                return value;
            }
        }
    }

    async fn handshake(&mut self) -> Value {
        let response = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": {"name": "live-mcp", "version": "0.1.0"}
                }),
            )
            .await;
        assert!(response.get("error").is_none(), "{response}");
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        response["result"].clone()
    }

    async fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let response = self
            .request("tools/call", json!({"name": name, "arguments": arguments}))
            .await;
        assert!(response.get("error").is_none(), "{response}");
        response["result"].clone()
    }

    fn send_tool_call(&mut self, id: i64, name: &str, arguments: Value) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments}
        }));
    }

    fn close(mut self) -> (std::process::ExitStatus, String) {
        drop(self.stdin.take());
        let status = self.child.wait().expect("wait mcp");
        if let Some(handle) = self.stderr.take() {
            let _ = handle.join();
        }
        let stderr = match self.stderr_buf.lock() {
            Ok(guard) => String::from_utf8_lossy(&guard).into_owned(),
            Err(_) => String::new(),
        };
        (status, stderr)
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn report(result: &Value) -> Value {
    let content = result["content"].as_array().expect("content");
    serde_json::from_str(content[0]["text"].as_str().expect("report text")).expect("report JSON")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_mcp_searches_executes_takes_over_hands_back_and_reads_the_note() {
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
            json!({"name": "Live MCP", "workspace": null}),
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
        let mut mcp = Mcp::start(&home, temp.path(), &["--space", &space, "mcp"]);
        let init = mcp.handshake().await;
        assert!(init["instructions"].as_str().is_some(), "{init}");

        let search = mcp.call_tool("search", json!({"query": "browser"})).await;
        assert_eq!(search["isError"], json!(false), "{search}");
        let search_text = search["content"][0]["text"].as_str().expect("search text");
        assert!(search_text.contains("pasokon.browserOpen("), "{search_text}");

        let script = "const page = await pasokon.browserOpen({ url: 'http://127.0.0.1:18765/' });\nconst state = await pasokon.browserState();\nawait pasokon.attachImage(await pasokon.screenshot());\nreturn state.page.title;";
        let executed = mcp
            .call_tool("execute", json!({"script": script, "timeoutSeconds": 90}))
            .await;
        assert_eq!(executed["isError"], json!(false), "{executed}");
        let value = report(&executed);
        assert_eq!(value["ok"], json!(true), "{value}");
        assert_eq!(value["result"], json!("Page One"), "{value}");
        assert_eq!(
            value["images"].as_array().map(Vec::len),
            Some(1),
            "{value}"
        );
        let content = executed["content"].as_array().expect("content");
        assert_eq!(content.len(), 2, "{executed}");
        assert_eq!(content[1]["type"], json!("image"));
        assert_eq!(content[1]["mimeType"], json!("image/jpeg"));
        assert!(!content[0]["text"].as_str().expect("text").contains("L3"));

        let request_id = 20;
        let loop_script = "for (let i = 0; i < 600; i++) {\n  await pasokon.getScreenSize();\n  await sleep(100);\n}\nreturn 'done';";
        mcp.send_tool_call(
            request_id,
            "execute",
            json!({"script": loop_script, "timeoutSeconds": 120}),
        );
        tokio::time::sleep(Duration::from_millis(900)).await;
        let taken = hub.take(id).await.expect("take control");
        let stopped = mcp.read_until_id(request_id, Duration::from_secs(30)).await;
        assert_eq!(stopped["result"]["isError"], json!(true), "{stopped}");
        let stopped_report = report(&stopped["result"]);
        assert_eq!(
            stopped_report["error"]["code"],
            json!("human_in_control"),
            "{stopped_report}"
        );
        hub.hand_back(
            id,
            taken.epoch,
            Some(Private::new("Live note for the agent")),
        )
        .expect("hand back");

        let read_note = mcp
            .call_tool(
                "execute",
                json!({
                    "script": "const answer = await pasokon.takeoverStatus({ waitSeconds: 0 }); return answer.notes;",
                    "timeoutSeconds": 30
                }),
            )
            .await;
        assert_eq!(read_note["isError"], json!(false), "{read_note}");
        let note_report = report(&read_note);
        assert_eq!(note_report["ok"], json!(true), "{note_report}");
        assert_eq!(
            note_report["result"],
            json!(["Live note for the agent"]),
            "{note_report}"
        );

        let (status, stderr) = mcp.close();
        assert_eq!(status.code(), Some(0), "stderr: {stderr}");
        assert!(stderr.is_empty(), "stderr: {stderr}");
        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
