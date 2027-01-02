//! What is left of a server when it is stopped, fails, or its job is given up.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::limits_guard::{patient_limits, short_limits};
use super::support::{Desk, expect_error, free_port, http_status, setup};

const SERVER_TAG: &str = "pasokon-dev-server";
/// A server that ignores Term, as one does that is still busy with its own clean-up.
const STUBBORN: &str = r#"
import http.server, os, signal, sys, threading
signal.signal(signal.SIGTERM, signal.SIG_IGN)
life = threading.Timer(30, os._exit, [1])
life.daemon = True
life.start()
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(int(sys.argv[2]))
        self.end_headers()
    def log_message(self, *args):
        pass
http.server.HTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
"#;

fn write_manifest(desk: &Desk, value: Value) {
    desk.host_write(".pasokon.json", value.to_string().as_bytes());
}

fn write_server(desk: &Desk, start: &str, port: u16) {
    desk.host_write("stubborn.py", STUBBORN.as_bytes());
    write_manifest(
        desk,
        json!({"start": start, "readyUrl": format!("http://127.0.0.1:{port}/")}),
    );
}

fn running(desk: &Desk) -> Option<bool> {
    desk.fake.managed_state(SERVER_TAG).map(|state| state.0)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Starts a tool call whose caller can leave.
async fn open(desk: &Desk, tool: &str) -> tokio::net::TcpStream {
    let body = json!({
        "space": {"id": desk.id.to_string()},
        "agent": {"id": "agent-a", "label": "Agent"},
        "args": {}
    })
    .to_string();
    let bytes = crate::http::encode(
        "POST",
        &format!("/v1/agent/tools/{tool}"),
        &desk.harness.agent_headers(),
        body.as_bytes(),
    );
    crate::http::open_and_send(desk.harness.port(), &bytes).await
}

/// Ends the caller's side and waits until the server has dropped the call.
async fn leave(mut stream: tokio::net::TcpStream) {
    stream.shutdown().await.expect("shutdown caller");
    let gone = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&gone);
    tokio::spawn(async move {
        let mut byte = [0u8; 1];
        while stream.read(&mut byte).await.is_ok_and(|count| count != 0) {}
        flag.store(true, Ordering::SeqCst);
    });
    crate::support::wait_until(
        || async { gone.load(Ordering::SeqCst).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}

/// Waits until the job whose caller has left has given its place back.
async fn wait_free(desk: &Desk) {
    crate::support::wait_until(
        || async { (desk.tool("project_sync").await.status == 200).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}

#[tokio::test]
async fn stop_ends_a_server_that_outlives_its_shell() {
    let _limits = short_limits(|limits| limits.stop_term_ms = 300).await;
    let desk = setup().await;
    for output in ["", " > server.log 2>&1"] {
        let port = free_port();
        write_server(
            &desk,
            &format!("cd . && python3 stubborn.py {port} 200{output}; true"),
            port,
        );
        let result = desk.tool_ok("project_setup").await;
        assert_eq!(result["ok"], json!(true), "{result}");
        assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
        assert_eq!(http_status(port, "/"), None, "{output:?}: it still answers");
        assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(false));
    }
}

#[tokio::test]
async fn a_server_whose_shell_ends_leaves_nothing_behind() {
    let _limits = short_limits(|limits| limits.stop_term_ms = 300).await;
    let desk = setup().await;
    let port = free_port();
    // The shell ends when the child answers already, so that one left behind would be seen.
    write_server(
        &desk,
        &format!("python3 stubborn.py {port} 500 & sleep 0.8"),
        port,
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["failed"], json!("server"), "{result}");
    assert_eq!(result["server"]["state"], json!("exited"));
    assert_eq!(http_status(port, "/"), None, "the child still answers");
}

#[tokio::test]
async fn a_slow_computer_still_gets_the_kill() {
    let _limits = short_limits(|limits| limits.stop_term_ms = 300).await;
    let desk = setup().await;
    let port = free_port();
    write_server(&desk, &format!("exec python3 stubborn.py {port} 200"), port);
    assert_eq!(desk.tool_ok("project_setup").await["ok"], json!(true));
    // The Term wait is 300 ms here, so the second question starts with about 110 ms left.
    desk.fake.list_delay(Duration::from_millis(170));
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
    assert_eq!(http_status(port, "/"), None);
}

#[tokio::test]
async fn a_late_start_answer_never_ends_the_next_jobs_server() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_server(&desk, &format!("exec python3 stubborn.py {port} 200"), port);
    desk.sync_ok().await;
    let mut hold = desk.fake.hold_start(SERVER_TAG);
    let caller = open(&desk, "project_start").await;
    hold.wait_entered().await;
    leave(caller).await;
    let response = desk.tool("project_start").await;
    expect_error(&response, 409, "space_busy", "The space is busy.");
    hold.release();
    wait_free(&desk).await;
    assert_eq!(running(&desk), Some(false));
    assert_eq!(desk.tool_ok("project_start").await["ok"], json!(true));
    crate::support::wait_until(
        || async { (http_status(port, "/") == Some(200)).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    // The old job's late stop must not end the new server; give it time to arrive.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(http_status(port, "/"), Some(200));
    desk.tool_ok("project_stop").await;
}

#[tokio::test]
async fn a_caller_that_leaves_during_the_copy_starts_and_stops_nothing() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_server(&desk, &format!("exec python3 stubborn.py {port} 200"), port);
    assert_eq!(desk.tool_ok("project_setup").await["ok"], json!(true));
    for manifest in [json!({}), json!({"setup": "echo ran > /dev/null"})] {
        write_manifest(&desk, manifest);
        let starts = desk.fake.managed_events().len();
        let mut hold = desk.fake.hold_op("commit");
        let caller = open(&desk, "project_setup").await;
        hold.wait_entered().await;
        leave(caller).await;
        hold.release();
        wait_free(&desk).await;
        assert_eq!(desk.fake.managed_events().len(), starts, "nothing may run");
        assert_eq!(http_status(port, "/"), Some(200));
    }
    desk.tool_ok("project_stop").await;
}

#[tokio::test]
async fn a_server_is_ended_although_the_computer_cannot_be_asked() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": "echo up > up.txt; exec sleep 60",
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let task = desk.spawn_tool("project_setup", "agent-a");
    crate::support::wait_until(
        || async { (!read(&desk.guest_path("up.txt")).is_empty()).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    desk.fake.fail_lists(1_000);
    let response = task.await.expect("setup task");
    assert_eq!(response.status, 500, "body: {}", response.text());
    crate::support::wait_until(
        || async { (running(&desk) == Some(false)).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}

#[tokio::test]
async fn output_of_a_loud_server_is_shown_and_missing_output_is_said() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    write_manifest(&desk, json!({"start": "exec yes a-loud-server"}));
    assert_eq!(desk.tool_ok("project_setup").await["ok"], json!(true));
    let status = crate::support::wait_until(
        || async {
            let status = desk.tool_ok("project_status").await;
            (status["truncated"] == json!(true)).then_some(status)
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(status["truncated"], json!(true), "{status}");
    desk.tool_ok("project_stop").await;

    write_manifest(&desk, json!({"start": "echo important; exec sleep 60"}));
    assert_eq!(desk.tool_ok("project_setup").await["ok"], json!(true));
    let status = crate::support::wait_until(
        || async {
            let status = desk.tool_ok("project_status").await;
            (status["output"] == json!("important\n") && status["truncated"] == json!(false))
                .then_some(status)
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(status["output"], json!("important\n"));
    assert_eq!(status["truncated"], json!(false));
    desk.fake.hang_attach(true);
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["output"], json!(""));
    assert_eq!(status["truncated"], json!(true));
    desk.tool_ok("project_stop").await;
}
