use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use pasokon::daemon::HostPorts;
use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{Desk, free_port, setup};

const SERVER_TAG: &str = "pasokon-dev-server";

fn write_manifest(desk: &Desk, value: Value) {
    let bytes = serde_json::to_vec(&value).expect("manifest json");
    desk.host_write(".pasokon.json", &bytes);
}

fn allowed(dir: &Path) -> HostPorts {
    let script = |name: &str, body: &str| {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("chmod script");
        path
    };
    HostPorts::with_limit(
        script("lsof", "printf 'p4242\\n'\nexit 0"),
        script("ps", "printf ' 4242 /opt/homebrew/bin/node\\n'\nexit 0"),
        Duration::from_secs(5),
    )
}

#[tokio::test]
async fn status_with_no_manifest_and_no_server_is_empty() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let status = desk.tool_ok("project_status").await;
    assert_eq!(
        status,
        json!({
            "manifest": "none",
            "details": [],
            "previewPort": null,
            "hostPort": null,
            "server": null,
            "output": "",
            "truncated": false
        })
    );
}

#[tokio::test]
async fn status_reads_the_manifest_preview_port_and_validity() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    write_manifest(
        &desk,
        json!({
            "$schema": "https://example.test/schema.json",
            "setup": ["true"],
            "start": "true",
            "readyUrl": "http://localhost:3000/app?x=1",
            "previewPort": 4321,
            "credentials": ["KEY"]
        }),
    );
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["manifest"], json!("ok"));
    assert_eq!(status["details"], json!([]));
    assert_eq!(status["previewPort"], json!(4321));
    assert_eq!(status["server"], json!(null));
    assert_eq!(status["output"], json!(""));
    assert_eq!(status["truncated"], json!(false));

    write_manifest(&desk, json!({"setup": []}));
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["manifest"], json!("invalid"));
    assert_eq!(
        status["details"],
        json!(["setup must be a command or a list of 1 to 10 commands."])
    );
    assert_eq!(status["previewPort"], json!(null));

    desk.host_remove(".pasokon.json");
    desk.host_symlink(".pasokon.json", "link-target");
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["manifest"], json!("invalid"));
    assert_eq!(
        status["details"],
        json!(["The .pasokon.json of this project could not be read."])
    );
}

#[tokio::test]
async fn status_with_a_running_server_shows_its_url_and_output() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": format!("python3 -m http.server {port} --bind 127.0.0.1"),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["manifest"], json!("ok"));
    assert_eq!(status["server"]["state"], json!("running"));
    assert_eq!(
        status["server"]["url"],
        json!(format!("http://127.0.0.1:{port}/"))
    );
    assert_eq!(status["server"]["exitCode"], json!(null));
    assert!(status["output"].is_string());
    assert_eq!(status["truncated"], json!(false));
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
}

#[tokio::test]
async fn status_shows_an_exited_server_with_its_exit_code_and_output() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    write_manifest(&desk, json!({"start": "echo final-line; exit 9"}));
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["failed"], json!("server"), "{result}");
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["manifest"], json!("ok"));
    assert_eq!(status["server"]["state"], json!("exited"));
    assert_eq!(status["server"]["exitCode"], json!(9));
    assert_eq!(status["server"]["url"], json!(null));
    let output = status["output"].as_str().expect("output");
    assert!(output.contains("final-line"), "{output}");
    assert_eq!(status["truncated"], json!(false));
}

#[tokio::test]
async fn status_answers_while_another_agent_holds_the_pen() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    write_manifest(&desk, json!({"setup": ["true"], "previewPort": 4321}));
    let mut hold = desk.fake.hold_op("compare");
    let task = desk.spawn_tool("project_setup", "agent-a");
    hold.wait_entered().await;
    let response = desk.tool_for("project_status", "agent-b").await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = &response.json()["result"];
    assert_eq!(result["manifest"], json!("ok"));
    assert_eq!(result["previewPort"], json!(4321));
    hold.release();
    let response = task.await.expect("setup task");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(false));
}

#[tokio::test]
async fn a_computer_without_a_workspace_still_answers_status() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let bare = desk.bare_space("Bare").await;
    let response = desk
        .harness
        .tool_id("project_status", bare, json!({}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(
        response.json()["result"],
        json!({
            "manifest": "none",
            "details": [],
            "previewPort": null,
            "hostPort": null,
            "server": null,
            "output": "",
            "truncated": false
        })
    );
}

#[tokio::test]
async fn a_list_with_a_wrong_tag_is_no_server() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": format!("python3 -m http.server {port} --bind 127.0.0.1"),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    desk.fake.wrong_list_tag(true);
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["manifest"], json!("ok"));
    assert_eq!(status["server"], json!(null));
    assert_eq!(status["output"], json!(""));
    assert_eq!(status["truncated"], json!(false));
    let stopped = desk.tool_ok("project_stop").await;
    assert_eq!(stopped["stopped"], json!(false));
    desk.fake.wrong_list_tag(false);
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["server"]["state"], json!("running"));
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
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
async fn status_shows_the_open_host_port_and_null_when_closed() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let tools = tempfile::TempDir::new().expect("tools");
    desk.harness.hub.set_host_ports(allowed(tools.path()));
    assert_eq!(
        desk.tool_ok("project_status").await["hostPort"],
        json!(null)
    );
    desk.harness
        .hub
        .open_port(desk.id, 5173)
        .await
        .expect("open port");
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["hostPort"], json!(5173));
    assert_eq!(status.as_object().expect("object").len(), 7);
    desk.harness
        .hub
        .close_port(desk.id)
        .await
        .expect("close port");
    assert_eq!(
        desk.tool_ok("project_status").await["hostPort"],
        json!(null)
    );
}
