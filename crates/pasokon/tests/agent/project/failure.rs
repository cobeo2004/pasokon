use std::time::Duration;

use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{Desk, free_port, setup};
use crate::support::wait_until;

fn write_manifest(desk: &Desk, value: Value) {
    let bytes = serde_json::to_vec(&value).expect("manifest json");
    desk.host_write(".pasokon.json", &bytes);
}

async fn wait_failure(desk: &Desk) -> Value {
    wait_until(
        || async {
            let project = desk.project_view().await;
            (!project["failure"].is_null() && project["job"].is_null())
                .then_some(project["failure"].clone())
        },
        Duration::from_secs(20),
    )
    .await
}

#[tokio::test]
async fn a_failed_setup_keeps_its_failure_output_until_dismissed_or_the_next_run() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    write_manifest(
        &desk,
        json!({
            "setup": ["printf OUT_MARK; printf ERR_MARK >&2; exit 2"]
        }),
    );
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let failure = wait_failure(&desk).await;
    assert_eq!(failure["code"], json!("setup_failed"), "{failure}");
    assert_eq!(
        failure["message"],
        json!("Setup command 1 of 1 failed with exit code 2."),
        "{failure}"
    );
    assert_eq!(failure["details"], json!([]), "{failure}");
    assert_eq!(failure["output"], json!(true), "{failure}");
    let output = desk.project_output().await.json();
    assert_eq!(output["truncated"], json!(false));
    let lines = output["lines"].as_array().expect("lines");
    let joined = lines
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("OUT_MARK"), "{joined}");
    assert!(joined.contains("ERR_MARK"), "{joined}");

    let response = desk.project_run("dismiss", json!(null)).await;
    assert_eq!(response.status, 200);
    let project = desk.project_view().await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(
        desk.project_output().await.json(),
        json!({"lines": [], "truncated": false})
    );
}

#[tokio::test]
async fn a_failed_server_and_an_invalid_file_set_their_failure_and_clear_on_the_next_run() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": "echo SERVER_MARK >&2; exit 5",
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let failure = wait_failure(&desk).await;
    assert_eq!(failure["code"], json!("server_failed"), "{failure}");
    assert_eq!(
        failure["message"],
        json!("The server stopped with exit code 5."),
        "{failure}"
    );
    assert_eq!(failure["output"], json!(true), "{failure}");
    let output = desk.project_output().await.json();
    assert!(
        output["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .any(|line| line
                .as_str()
                .is_some_and(|text| text.contains("SERVER_MARK"))),
        "{output}"
    );
    let project = desk.project_view().await;
    assert_eq!(project["server"]["state"], json!("exited"), "{project}");

    desk.host_write(".pasokon.json", b"{");
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let failure = wait_failure(&desk).await;
    assert_eq!(failure["code"], json!("manifest_invalid"), "{failure}");
    assert_eq!(
        failure["message"],
        json!("The .pasokon.json of this project is not valid."),
        "{failure}"
    );
    assert!(
        failure["details"]
            .as_array()
            .is_some_and(|details| !details.is_empty()),
        "{failure}"
    );
    assert_eq!(failure["output"], json!(false), "{failure}");
    assert_eq!(
        desk.project_output().await.json(),
        json!({"lines": [], "truncated": false})
    );
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["manifest"]["kind"] == json!("invalid")).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = desk.project_view().await;
    assert_eq!(project["manifest"]["kind"], json!("invalid"), "{project}");

    write_manifest(&desk, json!({"setup": ["true"]}));
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null()
                && project["failure"].is_null()
                && project["ready"] == json!(true))
            .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = desk.project_view().await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["ready"], json!(true), "{project}");
}

#[tokio::test]
async fn a_failed_copy_is_a_sync_failure_without_output() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    std::fs::write(desk.guest_path("foreign.txt"), b"mine").expect("foreign");
    desk.host_write("a.txt", b"a");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let failure = wait_failure(&desk).await;
    assert_eq!(failure["code"], json!("sync_failed"), "{failure}");
    assert_eq!(
        failure["message"],
        json!(
            "/workspace on this computer holds files that did not come from a sync. Move them away first."
        ),
        "{failure}"
    );
    assert_eq!(failure["details"], json!([]), "{failure}");
    assert_eq!(failure["output"], json!(false), "{failure}");
    let project = desk.project_view().await;
    assert_eq!(project["synced"], json!(null), "{project}");
}
