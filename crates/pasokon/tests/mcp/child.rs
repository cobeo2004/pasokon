use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::harness::{self, Harness};
use super::support::{Env, Wire, child_pids, children, code, pid_alive, process_args, with_args};
use super::wait::wait_until;

const STUCK: &str = "const a = []; a.length = 2**32 - 1; for (;;) a.reverse();";

static STUCK_RUNS: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();

async fn lock_stuck() -> tokio::sync::MutexGuard<'static, ()> {
    STUCK_RUNS
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await
}

async fn desk() -> (Harness, SpaceId, Env) {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    (harness, id, env)
}

fn report(response: &Value) -> Value {
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("report text");
    serde_json::from_str(text).expect("report JSON")
}

async fn wait_child(wire: &Wire) -> u32 {
    wait_until(
        || async {
            child_pids(wire.pid())
                .first()
                .copied()
                .or_else(|| children(wire.pid()).first().map(|(pid, _)| *pid))
        },
        Duration::from_secs(5),
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_a_stuck_script_kills_its_child_and_the_next_execute_works() {
    let _stuck = lock_stuck().await;
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let request_id = wire.next_id();
    let mut sent = request_id;
    wire.send_tool_call(
        &mut sent,
        "execute",
        json!({"script": STUCK, "timeoutSeconds": 300}),
    )
    .await;
    let _child = wait_child(&wire).await;
    let started = Instant::now();
    wire.notify(
        "notifications/cancelled",
        Some(json!({"requestId": request_id, "reason": "stuck"})),
    )
    .await;
    loop {
        if children(wire.pid()).is_empty() {
            break;
        }
        if started.elapsed() >= Duration::from_secs(2) {
            panic!("child stayed after cancel: {:?}", children(wire.pid()));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(started.elapsed() < Duration::from_secs(2));
    let next = wire
        .call_tool("execute", json!({"script": "return 1;"}))
        .await;
    assert_eq!(report(&next)["result"], json!(1));
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_of_stdin_while_stuck_ends_the_server_and_child_within_two_seconds() {
    let _stuck = lock_stuck().await;
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let mut request_id = wire.next_id();
    wire.send_tool_call(
        &mut request_id,
        "execute",
        json!({"script": STUCK, "timeoutSeconds": 300}),
    )
    .await;
    let child = wait_child(&wire).await;
    let started = Instant::now();
    wire.close_stdin().await;
    let status = wire
        .wait_exit(Duration::from_secs(2))
        .await
        .expect("server exits after stdin ends");
    assert_eq!(status.code(), Some(0));
    wait_until(
        || async { (!pid_alive(child)).then_some(()) },
        Duration::from_secs(2),
    )
    .await;
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sigkill_to_the_server_leaves_no_child_and_kills_the_desktop_command() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    let wire = code(&env, Some(&space)).await;
    let mut request_id = wire.next_id();
    wire.send_tool_call(
        &mut request_id,
        "execute",
        json!({
            "script": "return await pasokon.exec({ command: 'sleep 300000', timeoutSeconds: 600 });",
            "timeoutSeconds": 300
        }),
    )
    .await;
    let child = wait_child(&wire).await;
    wait_until(
        || async {
            (harness.mock.state.last_pid().is_some()
                && !harness.mock.state.started_processes().is_empty())
            .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let command_pid = harness.mock.state.last_pid().expect("pid");
    let started = Instant::now();
    wire.signal("KILL");
    wait_until(
        || async { (!pid_alive(child)).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
    wait_until(
        || async {
            harness
                .mock
                .state
                .signals()
                .contains(&(command_pid, pb::Signal::Kill as i32, true))
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_child_killed_from_outside_answers_backend_failed_and_the_next_execute_works() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let request_id = wire.next_id();
    let mut sent = request_id;
    wire.send_tool_call(
        &mut sent,
        "execute",
        json!({"script": "await sleep(60000); return 'done';", "timeoutSeconds": 300}),
    )
    .await;
    let child = wait_child(&wire).await;
    let status = std::process::Command::new("kill")
        .args(["-KILL", &child.to_string()])
        .status()
        .expect("kill child");
    assert!(status.success());
    let response = wire.read_until_id(request_id, Duration::from_secs(5)).await;
    assert_eq!(response["result"]["isError"], json!(true), "{response}");
    let value = report(&response);
    assert_eq!(value["error"]["code"], json!("backend_failed"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("The script could not be run."),
        "{value}"
    );
    let next = wire
        .call_tool("execute", json!({"script": "return 1;"}))
        .await;
    assert_eq!(report(&next)["result"], json!(1));
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ten_runs_leave_no_children_and_no_zombies() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    for value in 1..=10 {
        let response = wire
            .call_tool("execute", json!({"script": format!("return {value};")}))
            .await;
        assert_eq!(report(&response)["result"], json!(value));
    }
    assert!(
        children(wire.pid()).is_empty(),
        "{:?}",
        children(wire.pid())
    );
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stuck_script_times_out_and_its_child_is_gone() {
    let _stuck = lock_stuck().await;
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let request_id = wire.next_id();
    let mut sent = request_id;
    let started = Instant::now();
    wire.send_tool_call(
        &mut sent,
        "execute",
        json!({"script": STUCK, "timeoutSeconds": 1}),
    )
    .await;
    let response = wire.read_until_id(request_id, Duration::from_secs(4)).await;
    let value = report(&response);
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
    assert!(started.elapsed() < Duration::from_secs(4));
    wait_until(
        || async { children(wire.pid()).is_empty().then_some(()) },
        Duration::from_secs(1),
    )
    .await;
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_script_marker_is_not_in_the_child_arguments_or_on_stderr() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let marker = "SECRET_CHILD_ARGUMENT_MARKER";
    let mut wire = with_args(&env, &["--space", &space, "mcp"], &[("RUST_LOG", "trace")]).await;
    let script = format!(
        "console.log('{marker}');\nawait pasokon.typeText({{ text: '{marker}' }});\nawait sleep(1500);\nreturn '{marker}';"
    );
    let request_id = wire.next_id();
    let mut sent = request_id;
    wire.send_tool_call(&mut sent, "execute", json!({"script": script}))
        .await;
    let child = wait_child(&wire).await;
    let child_args = process_args(child);
    assert!(!child_args.contains(marker), "{child_args}");
    assert!(child_args.contains("script-worker"), "{child_args}");
    let server_args = process_args(wire.pid());
    assert!(!server_args.contains(marker), "{server_args}");
    let response = wire
        .read_until_id(request_id, Duration::from_secs(10))
        .await;
    let value = report(&response);
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!(marker), "{value}");
    assert_eq!(value["logs"], json!([marker]), "{value}");
    wire.close_stdin().await;
    let status = wire.wait_exit(Duration::from_secs(5)).await.expect("exit");
    assert_eq!(status.code(), Some(0));
    wire.finish_stdout();
    let stderr = wire.finish_stderr();
    assert!(stderr.is_empty(), "stderr: {stderr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn help_does_not_show_script_worker() {
    let env = Env::new();
    for args in [vec!["--help"], vec!["help"]] {
        let output = env.run(&args, &[], None);
        assert!(output.status.success(), "{args:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(!stdout.contains("script-worker"), "{args:?}: {stdout}");
    }
}
