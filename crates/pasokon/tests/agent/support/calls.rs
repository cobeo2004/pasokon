use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::pb;
use pasokon::backend::fake::Op;
use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};

use super::super::http;
use super::Harness;
use super::wait_until;

pub fn body(id: &str, who: &str, args: Value) -> String {
    json!({
        "space": {"id": id},
        "agent": {"id": who, "label": "Agent"},
        "args": args
    })
    .to_string()
}

pub fn spawn_tool(
    port: u16,
    headers: Vec<(String, String)>,
    name: &str,
    body: String,
) -> tokio::task::JoinHandle<http::Response> {
    let target = format!("/v1/agent/tools/{name}");
    tokio::spawn(
        async move { http::request(port, "POST", &target, &headers, body.as_bytes()).await },
    )
}

pub fn connects(harness: &Harness, id: SpaceId) -> usize {
    harness
        .fake
        .calls()
        .iter()
        .filter(|(op, space)| *op == Op::Connect && *space == Some(id))
        .count()
}

pub async fn drag_going(harness: &Harness, moves: usize) {
    wait_until(
        || async {
            let pointer = harness.observed_pointer();
            let down = pointer.iter().any(|item| item.contains("Down("));
            let count = pointer.iter().filter(|item| item.contains("Move(")).count();
            (down && count >= moves).then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
}

pub fn script(
    harness: &Harness,
    answer: impl Fn(&str) -> Option<(i32, Vec<u8>, Vec<u8>)> + Send + Sync + 'static,
) {
    harness
        .mock
        .state
        .script_handler
        .lock()
        .expect("handler lock")
        .replace(Arc::new(move |_state, line| answer(line)));
}

pub fn started_count(harness: &Harness) -> usize {
    harness.mock.state.started_processes().len()
}

pub async fn wait_pid(harness: &Harness) -> u32 {
    wait_until(
        || async { harness.mock.state.last_pid().map(|_| ()) },
        Duration::from_secs(3),
    )
    .await;
    harness.mock.state.last_pid().expect("pid")
}

pub fn signals(harness: &Harness) -> Vec<(u32, i32, bool)> {
    harness.mock.state.signals()
}

pub fn killed(harness: &Harness, pid: u32) -> bool {
    signals(harness).contains(&(pid, pb::Signal::Kill as i32, true))
}

pub async fn wait_killed(harness: &Harness, pid: u32) {
    wait_until(
        || async { killed(harness, pid).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
}

pub async fn sleep_task(harness: &Harness, id: SpaceId) -> tokio::task::JoinHandle<http::Response> {
    spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "exec",
        body(
            &id.to_string(),
            "agent-a",
            json!({"command": "sleep 300000", "timeoutSeconds": 600}),
        ),
    )
}

pub async fn start_under_way(
    harness: &Harness,
    id: SpaceId,
) -> (tokio::task::JoinHandle<http::Response>, u32) {
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "exec",
        body(
            &id.to_string(),
            "agent-a",
            json!({"command": "sleep 300000", "timeoutSeconds": 600}),
        ),
    );
    wait_until(
        || async {
            (started_count(harness) > 0 && harness.mock.state.last_pid().is_some()).then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    assert!(!task.is_finished(), "the start reply is held");
    (task, harness.mock.state.last_pid().expect("pid"))
}

pub fn workspace(harness: &Harness, name: &str) -> std::path::PathBuf {
    let path = harness.dir.path().join(name);
    std::fs::create_dir_all(&path).expect("workspace dir");
    std::fs::canonicalize(&path).expect("canonical workspace")
}

pub fn set_limit(harness: &Harness, bytes: u64) {
    harness
        .hub
        .set_limits(Limits {
            max_file_bytes: bytes,
            ..Limits::default()
        })
        .expect("set limits");
}

pub fn tree(root: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            found.push(
                path.strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned(),
            );
            if path.is_dir() {
                stack.push(path);
            }
        }
    }
    found.sort();
    found
}

pub async fn send_bytes(port: u16, bytes: &[u8]) -> http::Response {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect server");
    let (mut read, mut write) = stream.into_split();
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|pos| pos + 4)
        .expect("request head");
    write
        .write_all(&bytes[..split])
        .await
        .expect("send request head");
    let body = &bytes[split..];
    let mut offset = 0usize;
    let mut raw = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if complete_response(&raw) {
            break;
        }
        let write_next = offset < body.len();
        let end = (offset + 64 * 1024).min(body.len());
        let read_result = if write_next {
            tokio::select! {
                biased;
                result = read.read(&mut buf) => Some(result),
                result = write.write_all(&body[offset..end]) => {
                    match result {
                        Ok(()) => offset = end,
                        Err(_) => offset = body.len(),
                    }
                    None
                }
            }
        } else {
            Some(read.read(&mut buf).await)
        };
        if let Some(result) = read_result {
            match result {
                Ok(0) => break,
                Ok(n) => raw.extend_from_slice(&buf[..n]),
                Err(_) => break,
            }
        }
    }
    let _ = write.shutdown().await;
    http::parse(&raw)
}

fn complete_response(raw: &[u8]) -> bool {
    let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&raw[..pos]);
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().ok())
            .flatten()
    });
    match length {
        Some(length) => raw.len() >= pos + 4 + length,
        None => raw.ends_with(b"0\r\n\r\n"),
    }
}
