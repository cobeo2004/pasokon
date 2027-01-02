use std::time::Duration;

use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{Desk, free_port, setup};
use crate::support::wait_until;

const SERVER_TAG: &str = "pasokon-dev-server";

fn write_manifest(desk: &Desk, value: Value) {
    let bytes = serde_json::to_vec(&value).expect("manifest json");
    desk.host_write(".pasokon.json", &bytes);
}

async fn wait_job_gone(desk: &Desk) {
    wait_until(
        || async {
            let project = desk.project_view().await;
            project["job"].is_null().then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
}

async fn wait_no_processes(desk: &Desk) {
    wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}

#[tokio::test]
async fn cancel_stops_a_persons_checking_job_without_a_failure() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_upload("list.json");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    let project = desk.project_view().await;
    assert_eq!(project["job"]["step"], json!("checking"), "{project}");
    let cancelled = desk.project_run("cancel", json!(null)).await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.text());
    wait_job_gone(&desk).await;
    hold.release();
    let project = desk.project_view().await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["synced"], json!(null), "{project}");
    assert_eq!(desk.project_run("cancel", json!(null)).await.status, 200);
    wait_no_processes(&desk).await;
}

#[tokio::test]
async fn cancel_gives_an_agent_backend_failed_without_a_failure() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_upload("list.json");
    let task = desk.spawn_sync("agent-a");
    hold.wait_entered().await;
    let project = desk.project_view().await;
    assert_eq!(project["job"]["step"], json!("checking"), "{project}");
    assert_eq!(project["job"]["by"], json!("agent"), "{project}");
    let cancelled = desk.project_run("cancel", json!(null)).await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.text());
    wait_job_gone(&desk).await;
    hold.release();
    let response = task.await.expect("tool task");
    assert_eq!(response.status, 500, "{}", response.text());
    let body = response.json();
    assert_eq!(body["error"]["code"], json!("backend_failed"), "{body}");
    assert_eq!(
        body["error"]["message"],
        json!("A person cancelled this run."),
        "{body}"
    );
    let project = desk.project_view().await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["synced"], json!(null), "{project}");
    wait_no_processes(&desk).await;
}

#[tokio::test]
async fn cancel_stops_a_persons_setup_command_and_server_start() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "setup": ["sleep 60"],
            "start": format!("python3 -m http.server {port} --bind 127.0.0.1"),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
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
    let cancelled = desk.project_run("cancel", json!(null)).await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.text());
    wait_job_gone(&desk).await;
    let project = desk.project_view().await;
    assert_eq!(project["failure"], json!(null), "{project}");
    wait_no_processes(&desk).await;

    let desk = setup().await;
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": format!("python3 -m http.server {port} --bind 127.0.0.1"),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let mut hold = desk.fake.hold_start(SERVER_TAG);
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    let project = desk.project_view().await;
    assert_eq!(project["job"]["step"], json!("starting"), "{project}");
    let cancelled = desk.project_run("cancel", json!(null)).await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.text());
    wait_job_gone(&desk).await;
    hold.release();
    wait_no_processes(&desk).await;
    let project = desk.project_view().await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["server"], json!(null), "{project}");
}

#[tokio::test]
async fn cancel_during_commit_ends_with_the_copy_recorded() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_op("commit");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    let cancelled = desk.project_run("cancel", json!(null)).await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.text());
    hold.release();
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null() && project["synced"]["workspace"]["id"] == json!("ws-1"))
                .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = desk.project_view().await;
    assert_eq!(project["synced"]["files"], json!(1), "{project}");
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["ready"], json!(false), "{project}");
}

#[tokio::test]
async fn take_control_fails_a_persons_job_with_human_in_control_and_not_an_agents() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_upload("list.json");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    let take = desk.take().await;
    assert_eq!(take.status, 200, "{}", take.text());
    wait_job_gone(&desk).await;
    hold.release();
    let project = desk.project_view().await;
    assert_eq!(
        project["failure"]["code"],
        json!("human_in_control"),
        "{project}"
    );
    assert_eq!(
        project["failure"]["message"],
        json!("Human is in control."),
        "{project}"
    );
    assert_eq!(project["failure"]["details"], json!([]), "{project}");
    assert_eq!(project["failure"]["output"], json!(false), "{project}");
    assert_eq!(project["synced"], json!(null), "{project}");
    desk.hand_back();
    wait_no_processes(&desk).await;

    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_upload("list.json");
    let task = desk.spawn_sync("agent-b");
    hold.wait_entered().await;
    let take = desk.take().await;
    assert_eq!(take.status, 200, "{}", take.text());
    wait_job_gone(&desk).await;
    hold.release();
    let response = task.await.expect("tool task");
    assert_eq!(response.status, 409, "{}", response.text());
    assert_eq!(
        response.json()["error"]["code"],
        json!("human_in_control"),
        "{}",
        response.text()
    );
    let project = desk.project_view().await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["synced"], json!(null), "{project}");
    wait_no_processes(&desk).await;
}

#[tokio::test]
async fn take_control_during_commit_records_the_copy_and_the_persons_failure() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_op("commit");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    let take = desk.take().await;
    assert_eq!(take.status, 200, "{}", take.text());
    hold.release();
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null()
                && project["synced"]["workspace"]["id"] == json!("ws-1")
                && project["failure"]["code"] == json!("human_in_control"))
            .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = desk.project_view().await;
    assert_eq!(project["synced"]["files"], json!(1), "{project}");
    assert_eq!(
        project["failure"]["message"],
        json!("Human is in control."),
        "{project}"
    );
    assert_eq!(project["ready"], json!(false), "{project}");
}
