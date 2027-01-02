use std::time::Duration;

use pasokon::backend::fake::Op;
use pasokon::daemon::SpaceStatus;
use pasokon_core::{CoreError, ErrorCode};
use serde_json::{Value, json};

use super::limits_guard::{patient_limits, short_limits};
use super::support::{Desk, setup, workspace_id_source};
use crate::support::wait_until;

struct RouteWait;

impl Drop for RouteWait {
    fn drop(&mut self) {
        pasokon::daemon::set_project_route_wait_ms(4_000);
    }
}

fn write_manifest(desk: &Desk, value: Value) {
    desk.host_write(
        ".pasokon.json",
        &serde_json::to_vec(&value).expect("manifest"),
    );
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

async fn wait_status(desk: &Desk, wanted: impl Fn(&SpaceStatus) -> bool) {
    wait_until(
        || async {
            let status = desk
                .harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == desk.id)
                .map(|space| space.status);
            status.filter(|status| wanted(status)).map(|_| ())
        },
        Duration::from_secs(20),
    )
    .await;
}

#[tokio::test]
async fn a_late_start_failure_after_the_route_gave_up_is_recorded() {
    let _limits = short_limits(|_| {}).await;
    pasokon::daemon::set_project_route_wait_ms(40);
    let _wait = RouteWait;
    let desk = setup().await;
    desk.harness
        .hub
        .pause(desk.id, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    desk.harness
        .fake
        .delay_next_start(Duration::from_millis(160));
    desk.harness.fake.fail_next(
        Op::Start,
        CoreError::new(ErrorCode::BackendFailed, "The start failed."),
    );
    let response = desk.project_run("start", json!(null)).await;
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(response.text(), "{}");
    let project = wait_until(
        || async {
            let project = desk.project_view().await;
            (!project["failure"].is_null()).then_some(project)
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(
        project["failure"]["code"],
        json!("backend_failed"),
        "{project}"
    );
    assert_eq!(
        project["failure"]["message"],
        json!("The start failed."),
        "{project}"
    );
    assert_eq!(project["failure"]["output"], json!(false), "{project}");
}

#[tokio::test]
async fn a_failed_reset_delete_keeps_the_project_state() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    write_manifest(&desk, json!({"setup": ["true"]}));
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null() && project["ready"] == json!(true)).then_some(project)
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(project["synced"]["workspace"]["id"], json!("ws-1"));
    desk.harness.fake.fail_next(
        Op::Delete,
        CoreError::new(ErrorCode::BackendFailed, "The delete failed."),
    );
    let reset = desk
        .harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{}/run", desk.id),
            r#"{"op":"reset"}"#,
        )
        .await;
    assert_eq!(reset.status, 200, "{}", reset.text());
    wait_status(&desk, |status| {
        matches!(status, SpaceStatus::Failed { message } if message == "The delete failed.")
    })
    .await;
    let project = desk.project_view().await;
    assert_eq!(
        project["synced"]["workspace"]["id"],
        json!("ws-1"),
        "{project}"
    );
    assert_eq!(project["synced"]["files"], json!(2), "{project}");
    assert_eq!(project["ready"], json!(true), "{project}");
}

#[tokio::test]
async fn reset_while_a_commit_is_held_leaves_synced_null_and_a_new_job_runs() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut hold = desk.fake.hold_op("commit");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    tokio::time::timeout(Duration::from_secs(20), hold.wait_entered())
        .await
        .expect("commit held");
    let reset = desk
        .harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{}/run", desk.id),
            r#"{"op":"reset"}"#,
        )
        .await;
    assert_eq!(reset.status, 200, "{}", reset.text());
    wait_status(&desk, |status| matches!(status, SpaceStatus::Running)).await;
    let project = desk.project_view().await;
    assert!(project["synced"].is_null(), "{project}");
    assert!(project["job"].is_null(), "{project}");
    desk.harness.fake.set_client(desk.id, desk.client.clone());
    hold.release();

    let marker = desk.guest_path(".pasokon/synced.json");
    let source = workspace_id_source("ws-1");
    wait_until(
        || async {
            let value: Option<Value> = std::fs::read(&marker)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
            value
                .filter(|value| value["state"] == json!("done") && value["source"] == json!(source))
                .map(|_| ())
        },
        Duration::from_secs(20),
    )
    .await;
    // The reset must leave the saved copy cleared; give a late save time to show.
    tokio::time::sleep(Duration::from_millis(120)).await;
    let project = desk.project_view().await;
    assert!(project["synced"].is_null(), "{project}");

    wait_until(
        || async {
            let response = desk.project_run("sync", desk.workspace_json()).await;
            if response.status == 200 {
                return Some(());
            }
            assert_eq!(response.status, 409, "{}", response.text());
            None
        },
        Duration::from_secs(20),
    )
    .await;
    let project = wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null() && project["synced"]["workspace"]["id"] == json!("ws-1"))
                .then_some(project)
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(
        project["synced"]["workspace"]["id"],
        json!("ws-1"),
        "{project}"
    );
    assert_eq!(project["failure"], json!(null), "{project}");
}

#[tokio::test]
async fn a_commit_refused_as_another_project_clears_our_synced_copy() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    write_manifest(&desk, json!({"setup": ["true"]}));
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null() && project["ready"] == json!(true)).then_some(project)
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(project["synced"]["workspace"]["id"], json!("ws-1"));

    desk.host_write("a.txt", b"changed");
    let mut hold = desk.fake.hold_upload("parts/");
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    tokio::time::timeout(Duration::from_secs(20), hold.wait_entered())
        .await
        .expect("copy held");
    std::fs::write(
        desk.guest_path(".pasokon/synced.json"),
        serde_json::to_vec(&json!({
            "version": 1,
            "source": "other",
            "state": "done",
            "files": []
        }))
        .expect("marker"),
    )
    .expect("write marker");
    hold.release();
    let project = wait_job_done(&desk).await;
    assert!(project["synced"].is_null(), "{project}");
    assert_eq!(project["ready"], json!(false), "{project}");
}
