use std::time::Duration;

use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{Desk, setup};
use crate::support::wait_until;

fn write_manifest(desk: &Desk, value: Value) {
    let bytes = serde_json::to_vec(&value).expect("manifest json");
    desk.host_write(".pasokon.json", &bytes);
}

async fn wait_job_done(desk: &Desk) -> Value {
    wait_until(
        || async {
            let project = desk.project_view().await;
            project["job"].is_null().then_some(project)
        },
        Duration::from_secs(20),
    )
    .await
}

async fn wait_no_processes(desk: &Desk) {
    wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}

async fn run_space(desk: &Desk, op: &str) -> crate::http::Response {
    desk.harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{}/run", desk.id),
            &json!({"op": op}).to_string(),
        )
        .await
}

#[tokio::test]
async fn ready_follows_setup_and_sync_changes_and_reset_clears_the_project() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    write_manifest(&desk, json!({"setup": ["true"]}));
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk).await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["ready"], json!(true), "{project}");
    assert_eq!(project["synced"]["workspace"]["id"], json!("ws-1"));

    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk).await;
    assert_eq!(project["ready"], json!(true), "{project}");
    assert_eq!(project["failure"], json!(null), "{project}");

    desk.host_write("a.txt", b"changed");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk).await;
    assert_eq!(project["ready"], json!(false), "{project}");
    assert!(
        project["synced"]["bytes"].as_u64().expect("bytes") > 8,
        "{project}"
    );

    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk).await;
    assert_eq!(project["ready"], json!(true), "{project}");

    desk.host_remove("a.txt");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk).await;
    assert_eq!(project["ready"], json!(false), "{project}");
    assert_eq!(project["synced"]["files"], json!(1), "{project}");

    let reset = run_space(&desk, "reset").await;
    assert_eq!(reset.status, 200, "{}", reset.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["synced"].is_null() && project["ready"] == json!(false)).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = desk.project_view().await;
    assert_eq!(project["synced"], json!(null), "{project}");
    assert_eq!(project["ready"], json!(false), "{project}");
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["server"], json!(null), "{project}");
}

#[tokio::test]
async fn reset_and_delete_during_a_job_leave_no_process_or_registration() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_upload("list.json");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    let reset = run_space(&desk, "reset").await;
    assert_eq!(reset.status, 200, "{}", reset.text());
    hold.release();
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null() && project["synced"].is_null()).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    wait_no_processes(&desk).await;

    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_upload("list.json");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    let delete = run_space(&desk, "delete").await;
    assert_eq!(delete.status, 200, "{}", delete.text());
    hold.release();
    wait_until(
        || async {
            let response = desk.harness.op("GET", "/v1/operator/snapshot", "").await;
            let snapshot = response.json();
            let found = snapshot["snapshot"]["spaces"]
                .as_array()
                .is_some_and(|spaces| {
                    spaces
                        .iter()
                        .any(|space| space["id"] == json!(desk.id.to_string()))
                });
            (!found).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    wait_no_processes(&desk).await;
}

#[tokio::test]
async fn stopping_a_computer_during_a_job_leaves_no_process_or_registration() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    write_manifest(&desk, json!({"setup": ["sleep 60"]}));
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"]["step"] == json!("setup")).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let stop = run_space(&desk, "stop").await;
    assert_eq!(stop.status, 200, "{}", stop.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            project["job"].is_null().then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    wait_no_processes(&desk).await;
    let project = desk.project_view().await;
    assert_eq!(project["job"], json!(null), "{project}");
    assert_eq!(project["failure"], json!(null), "{project}");
    let project = desk.project_view().await;
    assert!(project["synced"].is_object(), "{project}");
}

#[tokio::test]
async fn closing_the_hub_during_a_job_leaves_no_process_or_registration() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_upload("list.json");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    desk.harness.hub.close(Duration::from_secs(2)).await;
    hold.release();
    wait_no_processes(&desk).await;
    let project = desk.project_view().await;
    assert_eq!(project["job"], json!(null), "{project}");
}
