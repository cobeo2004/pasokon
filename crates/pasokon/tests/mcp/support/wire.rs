use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};

use super::Env;

fn slots() -> &'static Arc<Semaphore> {
    static SLOTS: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SLOTS.get_or_init(|| Arc::new(Semaphore::new(4)))
}

pub struct Wire {
    /// Given back once the server has ended, so a test can start another without holding two.
    slot: Option<OwnedSemaphorePermit>,
    pub child: Child,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    lines: mpsc::UnboundedReceiver<String>,
    raw_lines: Arc<Mutex<Vec<String>>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_thread: Option<std::thread::JoinHandle<()>>,
    stdout_thread: Option<std::thread::JoinHandle<()>>,
    next_id: AtomicI64,
}

impl Wire {
    pub async fn start(env: &Env, args: &[&str], envs: &[(&str, &str)]) -> Self {
        let slot = slots().clone().acquire_owned().await.expect("slot");
        let mut command = Command::new(env!("CARGO_BIN_EXE_pasokon"));
        command
            .env_clear()
            .env("HOME", &env.home)
            .current_dir(&env.cwd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in envs {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("spawn pasokon mcp");
        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let stdout = child.stdout.take().expect("stdout");
        let stderr = child.stderr.take().expect("stderr");
        let (sender, receiver) = mpsc::unbounded_channel();
        let raw_lines = Arc::new(Mutex::new(Vec::new()));
        let raw_for_stdout = Arc::clone(&raw_lines);
        let stdout_thread = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else {
                    return;
                };
                if let Ok(mut guard) = raw_for_stdout.lock() {
                    guard.push(line.clone());
                }
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        let stderr_buf = Arc::new(Mutex::new(Vec::new()));
        let stderr_for_thread = Arc::clone(&stderr_buf);
        let stderr_thread = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let mut reader = BufReader::new(stderr);
            let _ = reader.read_to_end(&mut bytes);
            if let Ok(mut guard) = stderr_for_thread.lock() {
                guard.extend_from_slice(&bytes);
            }
        });
        Self {
            slot: Some(slot),
            child,
            stdin,
            lines: receiver,
            raw_lines,
            stderr: stderr_buf,
            stderr_thread: Some(stderr_thread),
            stdout_thread: Some(stdout_thread),
            next_id: AtomicI64::new(1),
        }
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn next_id(&self) -> i64 {
        self.next_id.fetch_add(1, Ordering::SeqCst)
    }
    pub async fn send(&self, value: &Value) {
        let mut bytes = serde_json::to_vec(value).expect("JSON message");
        bytes.push(b'\n');
        let stdin = Arc::clone(&self.stdin);
        let result = tokio::task::spawn_blocking(move || {
            let mut guard = stdin.lock().map_err(|_| ())?;
            let Some(handle) = guard.as_mut() else {
                return Err(());
            };
            handle
                .write_all(&bytes)
                .and_then(|()| handle.flush())
                .map_err(|_| ())
        })
        .await
        .expect("write task");
        result.expect("write MCP message");
    }
    pub async fn notify(&self, method: &str, params: Option<Value>) {
        let mut value = json!({"jsonrpc": "2.0", "method": method});
        if let Some(params) = params
            && let Some(object) = value.as_object_mut()
        {
            object.insert("params".to_string(), params);
        }
        self.send(&value).await;
    }
    pub async fn send_request(&self, id: i64, method: &str, params: Value) {
        let value = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        self.send(&value).await;
    }
    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id();
        self.send_request(id, method, params).await;
        self.read_until_id(id, Duration::from_secs(10)).await
    }
    pub async fn handshake(&mut self) -> Value {
        let response = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": {"name": "mcp-test", "version": "0.1.0"}
                }),
            )
            .await;
        assert!(
            response.get("error").is_none(),
            "initialize error: {response}"
        );
        self.notify("notifications/initialized", None).await;
        response["result"].clone()
    }
    pub async fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let mut id = self.next_id();
        self.send_tool_call(&mut id, name, arguments).await;
        self.read_until_id(id, Duration::from_secs(10)).await
    }
    pub async fn send_tool_call(&self, id: &mut i64, name: &str, arguments: Value) {
        let value = json!({
            "jsonrpc": "2.0",
            "id": *id,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments}
        });
        self.send(&value).await;
    }
    pub async fn read_message(&mut self, timeout: Duration) -> Option<Value> {
        let line = match tokio::time::timeout(timeout, self.lines.recv()).await {
            Ok(Some(line)) => line,
            _ => return None,
        };
        Some(serde_json::from_str(&line).expect("stdout line is JSON"))
    }
    pub async fn read_until_id(&mut self, id: i64, timeout: Duration) -> Value {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                panic!("no response for id {id} in time");
            }
            let line = match tokio::time::timeout(remaining, self.lines.recv()).await {
                Ok(Some(line)) => line,
                _ => panic!("no response for id {id} in time"),
            };
            let value: Value = serde_json::from_str(&line).expect("stdout line is JSON");
            if value.get("id").and_then(Value::as_i64) == Some(id) {
                return value;
            }
        }
    }
    pub async fn close_stdin(&self) {
        let stdin = Arc::clone(&self.stdin);
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(mut guard) = stdin.lock() {
                drop(guard.take());
            }
        })
        .await;
    }
    pub async fn wait_exit(&mut self, timeout: Duration) -> Option<ExitStatus> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                self.slot = None;
                return Some(status);
            }
            if tokio::time::Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    pub fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(self.pid().to_string())
            .status()
            .expect("run kill");
        assert!(status.success(), "kill -{name} failed");
    }
    pub fn stderr_text(&self) -> String {
        let bytes = match self.stderr.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => Vec::new(),
        };
        String::from_utf8_lossy(&bytes).into_owned()
    }
    pub fn finish_stderr(&mut self) -> String {
        if let Some(handle) = self.stderr_thread.take() {
            let _ = handle.join();
        }
        self.stderr_text()
    }
    pub fn finish_stdout(&mut self) {
        if let Some(handle) = self.stdout_thread.take() {
            let _ = handle.join();
        }
    }
    pub fn raw_lines(&self) -> Vec<String> {
        match self.raw_lines.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => Vec::new(),
        }
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(handle) = self.stderr_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.stdout_thread.take() {
            let _ = handle.join();
        }
    }
}
