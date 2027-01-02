use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::limits_guard::{patient_limits, short_limits};
use super::support::{self, Desk, expect_error, free_port, setup};

const SERVER_TAG: &str = "pasokon-dev-server";
const FLAKY_SCRIPT: &str = r#"
import http.server, sys
count = 0
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        global count
        count += 1
        self.send_response(500 if count == 1 else 200)
        self.end_headers()
        self.wfile.write(b"ok")
    def log_message(self, *args):
        pass
http.server.HTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
"#;
const REDIRECT_SCRIPT: &str = r#"
import http.server, sys
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(302)
        self.send_header("Location", "/elsewhere")
        self.end_headers()
    def log_message(self, *args):
        pass
http.server.HTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
"#;
const ENDLESS_SCRIPT: &str = r#"
import sys, time
chunk = b"x" * 4096
while True:
    sys.stdout.buffer.write(chunk)
    sys.stdout.buffer.flush()
    time.sleep(0.005)
"#;

fn write_manifest(desk: &Desk, value: Value) {
    let bytes = serde_json::to_vec(&value).expect("manifest json");
    desk.host_write(".pasokon.json", &bytes);
}

fn http_start(port: u16) -> String {
    format!("python3 -m http.server {port} --bind 127.0.0.1")
}

fn hand_back(desk: &Desk) {
    let epoch = desk
        .harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == desk.id)
        .expect("space")
        .lease
        .epoch;
    desk.harness
        .hub
        .hand_back(desk.id, epoch, None)
        .expect("hand back");
}

#[tokio::test]
async fn a_server_that_exits_at_once_is_a_failed_server_answer_with_its_output() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": "echo boom >&2; exit 7",
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(false), "{result}");
    assert_eq!(result["failed"], json!("server"));
    assert_eq!(result["server"]["state"], json!("exited"));
    assert_eq!(result["server"]["exitCode"], json!(7));
    assert_eq!(
        result["server"]["url"],
        json!(format!("http://127.0.0.1:{port}/"))
    );
    let output = result["output"].as_str().expect("output");
    assert!(output.contains("boom"), "{output}");
    assert_eq!(result["truncated"], json!(false));
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(
        desk.fake.managed_state(SERVER_TAG).map(|state| state.0),
        Some(false)
    );
}

#[tokio::test]
async fn a_server_that_never_answers_is_stopped_and_answers_failed() {
    let _limits = short_limits(|limits| limits.ready_ms = 1_500).await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": "echo waiting > waiting.txt; exec sleep 60",
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let started = Instant::now();
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(false), "{result}");
    assert_eq!(result["failed"], json!("server"));
    assert_eq!(result["server"]["state"], json!("exited"));
    assert_eq!(
        result["server"]["url"],
        json!(format!("http://127.0.0.1:{port}/"))
    );
    assert!(started.elapsed() < Duration::from_secs(20));
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(
        desk.fake.managed_state(SERVER_TAG).map(|state| state.0),
        Some(false)
    );
}

#[tokio::test]
async fn a_server_that_answers_500_then_200_becomes_ready() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    desk.host_write("flaky.py", FLAKY_SCRIPT.as_bytes());
    write_manifest(
        &desk,
        json!({
            "start": format!("python3 flaky.py {port}"),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    assert_eq!(result["server"]["state"], json!("running"));
    assert_eq!(support::http_status(port, "/"), Some(200));
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
}

#[tokio::test]
async fn a_redirect_is_ready() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    desk.host_write("redirect.py", REDIRECT_SCRIPT.as_bytes());
    write_manifest(
        &desk,
        json!({
            "start": format!("python3 redirect.py {port}"),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    assert_eq!(result["server"]["state"], json!("running"));
    assert_eq!(support::http_status(port, "/"), Some(302));
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
}

#[tokio::test]
async fn without_a_ready_url_the_server_is_ready_when_it_still_runs() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    write_manifest(&desk, json!({"start": "echo stable; exec sleep 60"}));
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    assert_eq!(result["server"]["state"], json!("running"));
    assert_eq!(result["server"]["url"], json!(null));
    assert_eq!(result["server"]["exitCode"], json!(null));
    let status = crate::support::wait_until(
        || async {
            let status = desk.tool_ok("project_status").await;
            status["output"]
                .as_str()
                .is_some_and(|output| output.contains("stable"))
                .then_some(status)
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(status["server"]["state"], json!("running"));
    assert!(
        status["output"]
            .as_str()
            .expect("output")
            .contains("stable")
    );
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
}

#[tokio::test]
async fn take_control_after_ready_leaves_the_server_running() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    let take = desk.take().await;
    assert_eq!(take.status, 200, "take: {}", take.text());
    // Take control must not stop the server; give a stray stop time to show.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(support::http_status(port, "/"), Some(200));
    assert_eq!(
        desk.fake.managed_state(SERVER_TAG).map(|state| state.0),
        Some(true)
    );
    hand_back(&desk);
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
}

#[tokio::test]
async fn project_start_needs_a_copy_and_a_start_command() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let response = desk.tool("project_start").await;
    expect_error(
        &response,
        500,
        "sync_failed",
        "The project was not copied yet. Use project_setup.",
    );
    assert_eq!(
        desk.fake.managed_pids(SERVER_TAG).len(),
        0,
        "no server or sync may start"
    );

    desk.host_write("a.txt", b"a");
    desk.sync_ok().await;
    write_manifest(&desk, json!({"setup": ["true"]}));
    let response = desk.tool("project_start").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        ".pasokon.json has no start command.",
    );
    let stopped = desk.tool("project_stop").await;
    assert_eq!(stopped.status, 200, "body: {}", stopped.text());
}

#[tokio::test]
async fn project_start_starts_without_syncing_and_answers_no_sync() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/"),
            "credentials": ["KEY"]
        }),
    );
    let setup_result = desk.tool_ok("project_setup").await;
    assert_eq!(setup_result["ok"], json!(true), "{setup_result}");
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
    let started = desk.tool_ok("project_start").await;
    assert_eq!(started["ok"], json!(true), "{started}");
    assert_eq!(started["failed"], json!(null));
    assert_eq!(started["sync"], json!(null));
    assert_eq!(started["commands"], json!([]));
    assert_eq!(started["server"]["state"], json!("running"));
    assert_eq!(started["missingCredentials"], json!(["KEY"]));
    assert_eq!(support::http_status(port, "/"), Some(200));
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
}

#[tokio::test]
async fn project_stop_kills_a_server_that_ignores_term_after_the_wait() {
    let _limits = short_limits(|limits| limits.stop_term_ms = 300).await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    let pid = desk.fake.managed_pids(SERVER_TAG)[0];
    desk.fake.ignore_term(true);
    let started = Instant::now();
    let stopped = desk.tool_ok("project_stop").await;
    assert_eq!(stopped["stopped"], json!(true));
    assert!(started.elapsed() >= Duration::from_millis(250));
    let events = desk.fake.managed_events();
    assert!(
        events
            .iter()
            .any(|event| event == &format!("signal:{pid}:15")),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| event == &format!("signal:{pid}:9")),
        "{events:?}"
    );
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(support::http_status(port, "/"), None);
}

#[tokio::test]
async fn project_stop_with_no_server_answers_false() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let stopped = desk.tool_ok("project_stop").await;
    assert_eq!(stopped["stopped"], json!(false));
    assert!(desk.fake.managed_events().is_empty());
}

#[tokio::test]
async fn project_start_does_not_follow_a_link_for_the_synced_marker() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    desk.host_write("a.txt", b"a");
    desk.sync_ok().await;
    let synced = desk.guest_path(".pasokon/synced.json");
    let real = desk.guest_path(".pasokon/real.json");
    std::fs::rename(&synced, &real).expect("rename synced marker");
    std::os::unix::fs::symlink("real.json", &synced).expect("link synced marker");
    let response = desk.tool("project_start").await;
    expect_error(
        &response,
        500,
        "sync_failed",
        "The project was not copied yet. Use project_setup.",
    );
    assert_eq!(desk.fake.managed_pids(SERVER_TAG).len(), 0);
}

#[tokio::test]
async fn project_start_does_not_follow_a_link_for_the_pasokon_folder() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    desk.host_write("a.txt", b"a");
    desk.sync_ok().await;
    let pasokon = desk.guest_path(".pasokon");
    let real = desk.guest_path(".pasokon-real");
    std::fs::rename(&pasokon, &real).expect("rename pasokon folder");
    std::os::unix::fs::symlink(".pasokon-real", &pasokon).expect("link pasokon folder");
    let response = desk.tool("project_start").await;
    expect_error(
        &response,
        500,
        "sync_failed",
        "The project was not copied yet. Use project_setup.",
    );
    assert_eq!(desk.fake.managed_pids(SERVER_TAG).len(), 0);
}

#[tokio::test]
async fn endless_output_stays_bounded_and_returns_promptly() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("endless.py", ENDLESS_SCRIPT.as_bytes());
    write_manifest(&desk, json!({"start": "python3 endless.py"}));
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    crate::support::wait_until(
        || async {
            let status = desk.tool_ok("project_status").await;
            (status["truncated"] == json!(true)).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let started = Instant::now();
    let status = desk.tool_ok("project_status").await;
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(status["server"]["state"], json!("running"));
    let output = status["output"].as_str().expect("output");
    assert!(output.len() <= 20_000, "output is {} bytes", output.len());
    assert_eq!(status["truncated"], json!(true));
    assert!(status["output"].is_string());
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}

#[tokio::test]
async fn an_attach_that_never_ends_returns_within_the_limit() {
    let _limits = short_limits(|limits| limits.attach_ms = 300).await;
    let desk = setup().await;
    write_manifest(&desk, json!({"start": "echo marker; exec sleep 60"}));
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    desk.fake.hang_attach(true);
    let started = Instant::now();
    let status = desk.tool_ok("project_status").await;
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(20), "took {elapsed:?}");
    assert_eq!(status["server"]["state"], json!("running"));
    assert!(status["output"].is_string());
    desk.fake.hang_attach(false);
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}
