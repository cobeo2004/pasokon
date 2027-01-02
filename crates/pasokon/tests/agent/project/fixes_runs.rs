//! A run that ends beside a reset, a stop or a close of the service.

use std::path::PathBuf;
use std::time::Duration;

use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{Desk, setup};
use crate::support::{calls, wait_until};

fn write_manifest(desk: &Desk, value: Value) {
    desk.host_write(
        ".pasokon.json",
        &serde_json::to_vec(&value).expect("manifest"),
    );
}

async fn wait_view(desk: &Desk, id: SpaceId, wanted: impl Fn(&Value) -> bool) -> Value {
    wait_until(
        || async {
            let project = desk.project_view_for(id).await;
            wanted(&project).then_some(project)
        },
        Duration::from_secs(20),
    )
    .await
}

/// A computer without its own workspace that holds `ws-1`, and the folder of another project.
async fn standalone(desk: &Desk, manifest: Value) -> (SpaceId, PathBuf) {
    let bare = desk.bare_space("Bare").await;
    desk.host_write("a.txt", b"a");
    write_manifest(desk, manifest);
    let other = desk.harness.dir.path().join("other");
    std::fs::create_dir_all(&other).expect("other folder");
    let other = std::fs::canonicalize(other).expect("other path");
    std::fs::write(other.join("b.txt"), b"b").expect("other file");
    let response = desk
        .project_run_for(bare, "setup", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_view(desk, bare, |project| {
        project["job"].is_null() && project["ready"] == json!(true)
    })
    .await;
    (bare, other)
}

fn other_workspace(path: &std::path::Path) -> Value {
    json!({"id": "ws-2", "name": "Other", "path": path.to_string_lossy()})
}

/// Takes the uploaded files away, as a computer that goes down in the middle would.
fn lose_stage(desk: &Desk) {
    for entry in std::fs::read_dir(desk.guest_path(".pasokon"))
        .expect("guest folder")
        .flatten()
    {
        if entry.file_name().to_string_lossy().starts_with("stage-") {
            std::fs::remove_dir_all(entry.path()).expect("stage removed");
        }
    }
}

#[tokio::test]
async fn a_reset_computer_shows_the_same_project_file_again() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    write_manifest(&desk, json!({"start": "exec sleep 30"}));
    wait_view(&desk, desk.id, |project| {
        project["manifest"]["kind"] == "ok"
    })
    .await;
    desk.harness
        .hub
        .reset(desk.id)
        .await
        .expect("reset starts")
        .wait()
        .await
        .expect("reset finishes");
    wait_view(&desk, desk.id, |project| {
        project["manifest"]["kind"] == "ok"
    })
    .await;
}

#[tokio::test]
async fn a_folder_that_comes_back_without_a_file_shows_none() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let (id, host) = desk.add_space("Late", "ws-9").await;
    std::fs::remove_dir_all(&host).expect("folder removed");
    // Wait past a folder-watcher round: the missing folder must leave the null view alone.
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    let seen = desk.project_view_for(id).await["manifest"].clone();
    if !seen.is_null() {
        return; // The watcher looked before the folder went.
    }
    std::fs::create_dir_all(&host).expect("folder back");
    wait_view(&desk, id, |project| project["manifest"]["kind"] == "none").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_commit_that_ends_after_a_stop_or_restart_is_recorded() {
    let _limits = patient_limits().await;
    for (op, fails) in [("stop", true), ("restart", true), ("stop", false)] {
        let desk = setup().await;
        let (bare, other) = standalone(&desk, json!({"setup": ["true"]})).await;
        let mut hold = desk.fake.hold_op("commit");
        let response = desk
            .project_run_for(bare, "sync", other_workspace(&other))
            .await;
        assert_eq!(response.status, 200, "{}", response.text());
        hold.wait_entered().await;
        let hub = &desk.harness.hub;
        let handle = if op == "stop" {
            hub.stop(bare).await
        } else {
            hub.restart(bare).await
        };
        handle.expect("let in").wait().await.expect("finished");
        if fails {
            lose_stage(&desk);
        }
        hold.release();
        let project = wait_view(&desk, bare, |project| project["ready"] == json!(false)).await;
        let wanted = if fails { Value::Null } else { json!("ws-2") };
        assert_eq!(
            project["synced"]["workspace"]["id"], wanted,
            "{op}: {project}"
        );
    }
}

#[tokio::test]
async fn an_agents_sync_that_waited_through_a_reset_copies_nothing() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let (bare, _) = standalone(&desk, json!({"setup": ["true"]})).await;
    let hub = &desk.harness.hub;
    let take = desk
        .harness
        .op("POST", &format!("/v1/operator/spaces/{bare}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "{}", take.text());
    let body = json!({
        "space": {"id": bare.to_string()},
        "agent": {"id": "a1", "label": "A"},
        "args": {},
    });
    let waiting = calls::spawn_tool(
        desk.harness.port(),
        desk.harness.agent_headers(),
        "project_sync",
        body.to_string(),
    );
    // Let the agent call settle into its wait on the lease; the reset must then copy nothing.
    tokio::time::sleep(Duration::from_millis(300)).await;
    hub.reset(bare)
        .await
        .expect("reset starts")
        .wait()
        .await
        .expect("reset finishes");
    desk.harness.fake.set_client(bare, desk.client.clone());
    let epoch = hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == bare)
        .expect("the computer")
        .lease
        .epoch;
    let _ = hub.hand_back(bare, epoch, None);
    let answer = tokio::time::timeout(Duration::from_secs(20), waiting)
        .await
        .expect("answered")
        .expect("joined");
    assert_eq!(answer.status, 403, "{}", answer.text());
    let project = desk.project_view_for(bare).await;
    assert!(project["synced"].is_null(), "{project}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_waits_for_a_commit_and_saves_what_it_did() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let (bare, other) = standalone(&desk, json!({"setup": ["true"]})).await;
    let mut hold = desk.fake.hold_op("commit");
    let response = desk
        .project_run_for(bare, "sync", other_workspace(&other))
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    let hub = desk.harness.hub.clone();
    let closing = tokio::spawn(async move { hub.close(Duration::from_secs(8)).await });
    // Close must not finish early while the commit is held; give it time to show.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!closing.is_finished(), "closed while the commit still ran");
    hold.release();
    tokio::time::timeout(Duration::from_secs(4), closing)
        .await
        .expect("closing ends soon after the commit")
        .expect("joined");
}

#[tokio::test]
async fn a_server_is_still_watched_when_the_copy_over_it_failed() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let end = desk.harness.dir.path().join("end-server");
    let start = format!("while [ ! -e '{}' ]; do sleep 0.05; done", end.display());
    let manifest = json!({"start": start});
    let (bare, other) = standalone(&desk, manifest).await;
    let mut hold = desk.fake.hold_op("commit");
    let response = desk
        .project_run_for(bare, "sync", other_workspace(&other))
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    hold.wait_entered().await;
    lose_stage(&desk);
    hold.release();
    let project = wait_view(&desk, bare, |project| project["synced"].is_null()).await;
    assert_eq!(project["server"]["state"], json!("running"), "{project}");
    std::fs::write(&end, b"").expect("server told to end");
    wait_view(&desk, bare, |project| {
        project["server"]["state"] != json!("running")
    })
    .await;
}
