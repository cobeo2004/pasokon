use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::pb;
use pasokon::backend::fake::Op;
use pasokon_core::SpaceId;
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
