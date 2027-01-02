use std::process::Command;

use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{free_port, setup};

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
}
