use std::time::Duration;

use serde_json::{Value, json};

use super::support::{self, Desk, expect_error, fast_timing, setup};
use crate::support::wait_until;
use pasokon_core::SpaceId;

fn write_manifest_at(root: &std::path::Path, value: Value) {
    let bytes = serde_json::to_vec(&value).expect("manifest json");
    std::fs::write(root.join(".pasokon.json"), bytes).expect("manifest");
}

async fn wait_job_done(desk: &Desk, id: SpaceId) -> Value {
    wait_until(
        || async {
            let project = desk.project_view_for(id).await;
            project["job"].is_null().then_some(project)
        },
        Duration::from_secs(6),
    )
    .await
}

async fn wait_synced(desk: &Desk, id: SpaceId, workspace_id: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    loop {
        let project = desk.project_view_for(id).await;
        if project["job"].is_null() && project["synced"]["workspace"]["id"] == json!(workspace_id) {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("wait_synced timed out: {project}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn an_agent_on_a_computer_without_a_workspace_needs_the_persons_sync() {
    fast_timing();
    let desk = setup().await;
    let bare = desk.bare_space("Bare").await;
    desk.host_write("a.txt", b"a");
    for tool in ["project_sync", "project_setup", "project_start"] {
        let response = desk.harness.tool_id(tool, bare, json!({})).await;
        expect_error(
            &response,
            403,
            "path_not_allowed",
            "This computer has no workspace yet. Ask the person to press Sync in Pasokon.",
        );
    }
    let response = desk
        .project_run_for(bare, "sync", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_synced(&desk, bare, "ws-1").await;
    let response = desk.harness.tool_id("project_sync", bare, json!({})).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = desk.project_view_for(bare).await;
    assert_eq!(project["synced"]["workspace"]["id"], json!("ws-1"));
}

#[tokio::test]
async fn setup_on_an_empty_computer_works_without_a_saved_sync() {
    fast_timing();
    let desk = setup().await;
    let bare = desk.bare_space("Bare").await;
    desk.host_write("a.txt", b"a");
    write_manifest_at(&desk.host, json!({"setup": ["true"]}));
    let response = desk
        .project_run_for(bare, "setup", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk, bare).await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["ready"], json!(true), "{project}");
    assert_eq!(project["synced"]["workspace"]["id"], json!("ws-1"));
}

#[tokio::test]
async fn a_saved_sync_and_marker_that_disagree_refuse_setup_and_start() {
    fast_timing();
    let desk = setup().await;
    let bare = desk.bare_space("Bare").await;
    desk.host_write("a.txt", b"a");
    write_manifest_at(&desk.host, json!({"start": "exec sleep 2"}));
    let response = desk
        .project_run_for(bare, "sync", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_synced(&desk, bare, "ws-1").await;
    std::fs::write(desk.guest_path("keep.txt"), b"keep").expect("keep");

    // Saved sync says ws-1, marker says another project.
    let marker = json!({
        "version": 1,
        "source": "other-source",
        "state": "done",
        "files": []
    });
    std::fs::write(
        desk.guest_path(".pasokon/synced.json"),
        serde_json::to_vec(&marker).expect("marker"),
    )
    .expect("marker write");
    let before = desk.snapshot();

    let response = desk
        .project_run_for(bare, "setup", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk, bare).await;
    assert_eq!(
        project["failure"]["code"],
        json!("sync_failed"),
        "{project}"
    );
    assert_eq!(
        project["failure"]["message"],
        json!("This computer holds another project. Press Sync to replace it."),
        "{project}"
    );
    assert_eq!(
        desk.snapshot(),
        before,
        "the refused setup changed the folder"
    );

    let response = desk.harness.tool_id("project_setup", bare, json!({})).await;
    expect_error(
        &response,
        500,
        "sync_failed",
        "This computer holds another project. Use project_sync to replace it.",
    );
    assert_eq!(desk.snapshot(), before);

    let response = desk.project_run_for(bare, "start", json!(null)).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk, bare).await;
    assert_eq!(
        project["failure"]["code"],
        json!("sync_failed"),
        "{project}"
    );
    assert_eq!(
        project["failure"]["message"],
        json!("This computer holds another project. Press Sync to replace it."),
        "{project}"
    );
    let response = desk.harness.tool_id("project_start", bare, json!({})).await;
    expect_error(
        &response,
        500,
        "sync_failed",
        "This computer holds another project. Use project_sync to replace it.",
    );

    // Saved sync says ws-b, marker says ws-1.
    let host_b = desk.harness.dir.path().join("host-b");
    std::fs::create_dir_all(&host_b).expect("host b");
    std::fs::write(host_b.join("b.txt"), b"b").expect("b");
    write_manifest_at(&host_b, json!({"start": "exec sleep 2"}));
    let host_b = std::fs::canonicalize(host_b).expect("canonical b");
    let workspace_b = json!({
        "id": "ws-b",
        "name": "Workspace B",
        "path": host_b.to_string_lossy(),
    });
    let response = desk
        .project_run_for(bare, "sync", workspace_b.clone())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_synced(&desk, bare, "ws-b").await;
    let marker_a = json!({
        "version": 1,
        "source": support::workspace_id_source("ws-1"),
        "state": "done",
        "files": []
    });
    std::fs::write(
        desk.guest_path(".pasokon/synced.json"),
        serde_json::to_vec(&marker_a).expect("marker"),
    )
    .expect("marker write");
    let response = desk
        .project_run_for(bare, "setup", workspace_b.clone())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk, bare).await;
    assert_eq!(
        project["failure"]["code"],
        json!("sync_failed"),
        "{project}"
    );
    assert_eq!(
        project["failure"]["message"],
        json!("This computer holds another project. Press Sync to replace it."),
        "{project}"
    );
    let response = desk.project_run_for(bare, "start", json!(null)).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk, bare).await;
    assert_eq!(
        project["failure"]["code"],
        json!("sync_failed"),
        "{project}"
    );
    assert_eq!(
        project["failure"]["message"],
        json!("This computer holds another project. Press Sync to replace it."),
        "{project}"
    );

    // Sync replaces the folder again and setup can run.
    let response = desk
        .project_run_for(bare, "sync", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_synced(&desk, bare, "ws-1").await;
    write_manifest_at(&desk.host, json!({"setup": ["true"]}));
    let response = desk
        .project_run_for(bare, "setup", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk, bare).await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["ready"], json!(true), "{project}");
}

#[tokio::test]
async fn an_unfinished_applying_marker_is_nothing_for_start_but_still_checked_for_setup() {
    fast_timing();
    let desk = setup().await;
    let bare = desk.bare_space("Bare").await;
    desk.host_write("a.txt", b"a");
    write_manifest_at(&desk.host, json!({"start": "exec sleep 2"}));
    let response = desk
        .project_run_for(bare, "sync", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_synced(&desk, bare, "ws-1").await;
    let marker = json!({
        "version": 1,
        "source": "",
        "state": "applying",
        "files": []
    });
    std::fs::write(
        desk.guest_path(".pasokon/synced.json"),
        serde_json::to_vec(&marker).expect("marker"),
    )
    .expect("marker write");

    let response = desk.project_run_for(bare, "start", json!(null)).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk, bare).await;
    assert_eq!(
        project["failure"]["code"],
        json!("sync_failed"),
        "{project}"
    );
    assert_eq!(
        project["failure"]["message"],
        json!("Press Sync first."),
        "{project}"
    );
    let response = desk.harness.tool_id("project_start", bare, json!({})).await;
    expect_error(
        &response,
        500,
        "sync_failed",
        "The project was not copied yet. Use project_setup.",
    );

    write_manifest_at(&desk.host, json!({"setup": ["true"]}));
    let response = desk
        .project_run_for(bare, "setup", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    let project = wait_job_done(&desk, bare).await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["ready"], json!(true), "{project}");
}
