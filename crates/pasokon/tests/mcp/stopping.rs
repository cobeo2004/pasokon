use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::harness::{self, Harness};
use super::support::{Env, code};
use super::wait::wait_until;

const LONG_EXEC: &str =
    "return await pasokon.exec({ command: 'sleep 300000', timeoutSeconds: 600 });";

async fn desk() -> (Harness, SpaceId, Env) {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    (harness, id, env)
}

async fn wait_command_started(harness: &Harness) -> u32 {
    wait_until(
        || async {
            (harness.mock.state.last_pid().is_some()
                && !harness.mock.state.started_processes().is_empty())
            .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    harness.mock.state.last_pid().expect("pid")
}

async fn wait_killed(harness: &Harness, pid: u32) {
    wait_until(
        || async {
            harness
                .mock
                .state
                .signals()
                .contains(&(pid, pb::Signal::Kill as i32, true))
                .then_some(())
        },
        Duration::from_secs(2),
    )
    .await;
}

fn report(response: &Value) -> Value {
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("report text");
    serde_json::from_str(text).expect("report JSON")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_exec_kills_the_command_and_the_next_request_works() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let request_id = wire.next_id();
    let mut sent_id = request_id;
    wire.send_tool_call(
        &mut sent_id,
        "execute",
        json!({"script": LONG_EXEC, "timeoutSeconds": 300}),
    )
    .await;
    let pid = wait_command_started(&harness).await;
    wire.notify(
        "notifications/cancelled",
        Some(json!({"requestId": request_id, "reason": "test cancel"})),
    )
    .await;
    wait_killed(&harness, pid).await;
    let deadline = Instant::now() + Duration::from_millis(400);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match wire.read_message(remaining).await {
            Some(message) => {
                assert_ne!(
                    message["id"].as_i64(),
                    Some(request_id),
                    "an answer came for the cancelled id: {message}"
                );
            }
            None => break,
        }
    }
    let next = wire.call_tool("search", json!({})).await;
    assert_eq!(next["result"]["isError"], json!(false), "{next}");
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_of_stdin_kills_exec_and_exits_zero_within_two_seconds() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let mut request_id = wire.next_id();
    wire.send_tool_call(
        &mut request_id,
        "execute",
        json!({"script": LONG_EXEC, "timeoutSeconds": 300}),
    )
    .await;
    let pid = wait_command_started(&harness).await;
    wire.close_stdin().await;
    let status = wire
        .wait_exit(Duration::from_secs(2))
        .await
        .expect("server exits after stdin ends");
    assert_eq!(status.code(), Some(0));
    wait_killed(&harness, pid).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sigterm_kills_exec_and_exits_143_within_two_seconds() {
    signal_exits("TERM", 143).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sigint_kills_exec_and_exits_130_within_two_seconds() {
    signal_exits("INT", 130).await;
}

async fn signal_exits(name: &str, expected_code: i32) {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let mut request_id = wire.next_id();
    wire.send_tool_call(
        &mut request_id,
        "execute",
        json!({"script": LONG_EXEC, "timeoutSeconds": 300}),
    )
    .await;
    let pid = wait_command_started(&harness).await;
    wire.signal(name);
    let status = wire
        .wait_exit(Duration::from_secs(2))
        .await
        .expect("server exits after a signal");
    assert_eq!(status.code(), Some(expected_code));
    wait_killed(&harness, pid).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_person_taking_control_stops_the_script_and_nothing_more_reaches_the_desktop() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let mut request_id = wire.next_id();
    let script = "try {\nawait pasokon.drag({ fromX: 0, fromY: 0, toX: 1000, toY: 0 });\nconsole.log('after');\n} catch (e) { console.log('caught ' + e.code); await pasokon.getScreenSize(); } finally { console.log('finally'); }\nreturn 'done';";
    wire.send_tool_call(
        &mut request_id,
        "execute",
        json!({"script": script, "timeoutSeconds": 10}),
    )
    .await;
    wait_until(
        || async {
            let pointer = harness.observed_pointer();
            let down = pointer.iter().any(|item| item.contains("Down("));
            let moves = pointer.iter().filter(|item| item.contains("Move(")).count();
            (down && moves >= 2).then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    let _taken = harness.hub.take(id).await.expect("take");
    let response = wire.read_until_id(request_id, Duration::from_secs(5)).await;
    assert_eq!(response["result"]["isError"], json!(true), "{response}");
    let value = report(&response);
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("human_in_control"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("Human is in control."),
        "{value}"
    );
    assert_eq!(value["logs"], json!([]), "{value}");
    assert_eq!(value["callsMade"], json!(1), "{value}");
    let count = harness.observed_pointer().len();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(
        harness.observed_pointer().len(),
        count,
        "a call ran after the stop"
    );
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_looping_script_stops_when_a_person_takes_control() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let mut request_id = wire.next_id();
    let script = "for (let i = 0; i < 600; i++) {\n  await pasokon.getScreenSize();\n  await sleep(100);\n}\nreturn 'done';";
    wire.send_tool_call(
        &mut request_id,
        "execute",
        json!({"script": script, "timeoutSeconds": 120}),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let _taken = harness.hub.take(id).await.expect("take");
    let response = wire.read_until_id(request_id, Duration::from_secs(5)).await;
    let value = report(&response);
    assert_eq!(value["error"]["code"], json!("human_in_control"), "{value}");
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_of_stdin_ends_script_and_server_though_the_client_no_longer_reads() {
    // The second time a malformed message is there too, and rmcp waits to answer it.
    for malformed in [false, true] {
        let (harness, id, env) = desk().await;
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_pasokon"))
            .env_clear()
            .env("HOME", &env.home)
            .current_dir(&env.cwd)
            .args(["--space", &id.to_string(), "mcp"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn");
        let mut stdin = child.stdin.take().expect("stdin");
        let mut send = |value: Value| {
            use std::io::Write as _;
            writeln!(stdin, "{value}").expect("write");
        };
        send(
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "mcp-test", "version": "0.1.0"}}}),
        );
        send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        send(
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "execute", "arguments": {"script": LONG_EXEC, "timeoutSeconds": 300}}}),
        );
        let pid = wait_command_started(&harness).await;
        for id in 2..60 {
            send(
                json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
                "name": "search", "arguments": {"query": "a", "includeSchema": true}}}),
            );
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        if malformed {
            send(json!({"jsonrpc": "2.0", "id": 99, "method": 5}));
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        drop(stdin);
        wait_killed(&harness, pid).await;
        let deadline = Instant::now() + Duration::from_secs(4);
        let status = loop {
            if let Some(status) = child.try_wait().expect("try_wait") {
                break Some(status);
            }
            if Instant::now() > deadline {
                break None;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(
            status.and_then(|s| s.code()),
            Some(0),
            "malformed: {malformed}"
        );
    }
}
