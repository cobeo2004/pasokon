use std::process::Command;
use std::time::Duration;

use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{free_port, setup};
use crate::support::wait_until;

const SECRET: &str = "s3cr3t-sync-marker";
const COMMAND: &str = "PRIVATE_COMMAND_MARKER_73a1";
const OUTPUT: &str = "PRIVATE_OUTPUT_MARKER_73a1";
const SERVER_OUTPUT: &str = "PRIVATE_SERVER_OUTPUT_73a1";
const URL: &str = "PRIVATE_URL_MARKER_73a1";
const FIELD: &str = "PRIVATE_FIELD_MARKER_73a1";
const CREDENTIAL: &str = "PRIVATE_CREDENTIAL_MARKER_73a1";

fn markers() -> [&'static str; 7] {
    [
        SECRET,
        COMMAND,
        OUTPUT,
        SERVER_OUTPUT,
        URL,
        FIELD,
        CREDENTIAL,
    ]
}

#[tokio::test]
async fn service_log_has_no_paths_names_or_contents() {
    if std::env::var_os("PASOKON_PROJECT_PRIVACY_CHILD").is_some() {
        child_body().await;
        return;
    }
    let _limits = patient_limits().await;
    let executable = std::env::current_exe().expect("current exe");
    let output = tokio::task::spawn_blocking(move || {
        Command::new(executable)
            .arg("--exact")
            .arg("project::privacy::service_log_has_no_paths_names_or_contents")
            .arg("--nocapture")
            .env("PASOKON_PROJECT_PRIVACY_CHILD", "1")
            .output()
            .expect("child")
    })
    .await
    .expect("child task");
    assert!(
        output.status.success(),
        "child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for marker in markers() {
        assert!(!String::from_utf8_lossy(&output.stderr).contains(marker));
        assert!(!String::from_utf8_lossy(&output.stdout).contains(marker));
    }
}

async fn child_body() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write(&format!("{SECRET}-dir/{SECRET}.txt"), SECRET.as_bytes());
    desk.host_write(&format!("{SECRET}.pem"), SECRET.as_bytes());
    let result = desk.sync_ok().await;
    assert_eq!(result["skippedSecrets"], json!([format!("{SECRET}.pem")]));
    assert_eq!(
        desk.guest_read(&format!("{SECRET}-dir/{SECRET}.txt")),
        SECRET.as_bytes()
    );

    let port = free_port();
    let manifest = json!({
        "setup": [
            format!("echo {OUTPUT}; echo {COMMAND} > written.txt")
        ],
        "start": format!("echo {SERVER_OUTPUT}; exit 2"),
        "readyUrl": format!("http://127.0.0.1:{port}/{URL}?q={URL}"),
        "previewPort": 4173,
        "credentials": [CREDENTIAL]
    });
    let bytes = serde_json::to_vec(&manifest).expect("manifest");
    desk.host_write(".pasokon.json", &bytes);
    let setup_result = desk.tool_ok("project_setup").await;
    assert_eq!(setup_result["ok"], json!(false), "{setup_result}");
    assert_eq!(setup_result["failed"], json!("server"), "{setup_result}");
    assert!(
        setup_result["output"]
            .as_str()
            .unwrap_or("")
            .contains(SERVER_OUTPUT)
    );
    assert!(
        setup_result["server"]["url"]
            .as_str()
            .unwrap_or("")
            .contains(URL)
    );
    assert_eq!(setup_result["missingCredentials"], json!([CREDENTIAL]));

    let bad = serde_json::to_vec(&json!({FIELD: 1})).expect("invalid manifest");
    desk.host_write(".pasokon.json", &bad);
    let status = desk.tool_ok("project_status").await;
    assert_eq!(status["manifest"], json!("invalid"));
    assert!(status["details"].to_string().contains(FIELD));

    let failing = serde_json::to_vec(&json!({
        "setup": [format!("echo {OUTPUT}; echo {COMMAND}; exit 1")]
    }))
    .expect("failing manifest");
    desk.host_write(".pasokon.json", &failing);
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            (!project["failure"].is_null() && project["job"].is_null()).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = desk.project_view().await;
    assert_eq!(project["failure"]["code"], json!("setup_failed"));
    assert_eq!(project["failure"]["output"], json!(true));
    let output = desk.project_output().await;
    assert!(
        output.json()["lines"].to_string().contains(OUTPUT),
        "{}",
        output.text()
    );

    let valid = serde_json::to_vec(&json!({
        "start": format!("echo {SERVER_OUTPUT}; exec sleep 0.6"),
        "readyUrl": format!("http://127.0.0.1:{port}/{URL}?q={URL}"),
        "previewPort": 4173,
        "credentials": [CREDENTIAL]
    }))
    .expect("valid manifest");
    desk.host_write(".pasokon.json", &valid);
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["manifest"]["kind"] == json!("ok")
                && project["manifest"]["start"] == json!(true))
            .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    desk.host_write(".pasokon.json", &bad);
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["manifest"]["kind"] == json!("invalid")
                && project["manifest"]["details"].to_string().contains(FIELD))
            .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;

    let watcher_manifest = serde_json::to_vec(&json!({
        "start": format!("echo {SERVER_OUTPUT}; exec sleep 0.6"),
        "readyUrl": format!("http://127.0.0.1:{port}/")
    }))
    .expect("watcher manifest");
    desk.host_write(".pasokon.json", &watcher_manifest);
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null() && project["server"]["state"] == json!("exited"))
                .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
}
