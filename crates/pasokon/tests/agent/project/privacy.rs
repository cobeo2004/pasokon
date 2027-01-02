use std::process::Command;

use serde_json::json;

use super::support::setup;

const SECRET: &str = "s3cr3t-sync-marker";

#[test]
fn service_log_has_no_paths_names_or_contents() {
    if std::env::var_os("PASOKON_PROJECT_PRIVACY_CHILD").is_some() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(child_body());
        return;
    }
    let executable = std::env::current_exe().expect("current exe");
    let output = Command::new(executable)
        .arg("--exact")
        .arg("project::privacy::service_log_has_no_paths_names_or_contents")
        .arg("--nocapture")
        .env("PASOKON_PROJECT_PRIVACY_CHILD", "1")
        .output()
        .expect("child");
    assert!(
        output.status.success(),
        "child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stderr).contains(SECRET));
    assert!(!String::from_utf8_lossy(&output.stdout).contains(SECRET));
}

async fn child_body() {
    let desk = setup().await;
    desk.host_write(&format!("{SECRET}-dir/{SECRET}.txt"), SECRET.as_bytes());
    desk.host_write(&format!("{SECRET}.pem"), SECRET.as_bytes());
    let result = desk.sync_ok().await;
    assert_eq!(result["skippedSecrets"], json!([format!("{SECRET}.pem")]));
    assert_eq!(
        desk.guest_read(&format!("{SECRET}-dir/{SECRET}.txt")),
        SECRET.as_bytes()
    );
}
