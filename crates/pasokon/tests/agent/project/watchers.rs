use std::sync::mpsc;
use std::time::Duration;

use pasokon::daemon::Clock;
use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{Desk, setup};
use crate::support::wait_until;

fn write_manifest_at(root: &std::path::Path, value: Value) {
    let bytes = serde_json::to_vec(&value).expect("manifest json");
    std::fs::write(root.join(".pasokon.json"), bytes).expect("manifest");
}

async fn wait_manifest(desk: &Desk, id: SpaceId, check: impl Fn(&Value) -> bool) -> Value {
    wait_until(
        || async {
            let project = desk.project_view_for(id).await;
            check(&project["manifest"]).then_some(project)
        },
        Duration::from_secs(20),
    )
    .await
}

#[tokio::test]
async fn the_file_watcher_follows_a_manifest_that_appears_changes_breaks_and_goes() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    wait_manifest(&desk, desk.id, |manifest| {
        *manifest == json!({"kind": "none"})
    })
    .await;

    write_manifest_at(&desk.host, json!({"start": "true", "previewPort": 4321}));
    let project = wait_manifest(&desk, desk.id, |manifest| {
        manifest["kind"] == json!("ok")
            && manifest["previewPort"] == json!(4321)
            && manifest["start"] == json!(true)
    })
    .await;
    assert_eq!(project["manifest"]["kind"], json!("ok"), "{project}");

    write_manifest_at(&desk.host, json!({"setup": ["true"]}));
    wait_manifest(&desk, desk.id, |manifest| {
        manifest["kind"] == json!("ok")
            && manifest["previewPort"] == json!(null)
            && manifest["start"] == json!(false)
    })
    .await;

    write_manifest_at(&desk.host, json!({"setup": [1]}));
    wait_manifest(&desk, desk.id, |manifest| {
        manifest["kind"] == json!("invalid")
            && manifest["details"]
                .as_array()
                .is_some_and(|details| !details.is_empty())
    })
    .await;

    std::fs::remove_file(desk.host.join(".pasokon.json")).expect("remove manifest");
    wait_manifest(&desk, desk.id, |manifest| {
        *manifest == json!({"kind": "none"})
    })
    .await;
}

#[tokio::test]
async fn a_standalone_computer_has_a_null_manifest_until_a_person_syncs() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let bare = desk.bare_space("Bare").await;
    write_manifest_at(&desk.host, json!({"setup": ["true"]}));
    let project = desk.project_view_for(bare).await;
    assert_eq!(project["manifest"], json!(null), "{project}");
    let response = desk
        .project_run_for(bare, "sync", desk.workspace_json())
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_until(
        || async {
            let project = desk.project_view_for(bare).await;
            (project["synced"]["workspace"]["id"] == json!("ws-1")).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    wait_manifest(&desk, bare, |manifest| {
        manifest["kind"] == json!("ok") && manifest["start"] == json!(false)
    })
    .await;
}

#[tokio::test]
async fn a_hanging_folder_keeps_its_last_view_and_does_not_hold_up_another() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let (other, other_host) = desk.add_space("Other", "ws-2").await;
    write_manifest_at(&desk.host, json!({"start": "true"}));
    write_manifest_at(&other_host, json!({"start": "true"}));
    wait_manifest(&desk, desk.id, |manifest| manifest["start"] == json!(true)).await;
    wait_manifest(&desk, other, |manifest| manifest["start"] == json!(true)).await;

    let (release, wait) = mpsc::channel::<()>();
    let hook_path = desk
        .host
        .join(".pasokon.json")
        .to_string_lossy()
        .into_owned();
    desk.harness.server.set_host_open_hook(&hook_path, move || {
        let _ = wait.recv();
    });
    write_manifest_at(&desk.host, json!({"setup": ["true"]}));
    write_manifest_at(&other_host, json!({"setup": ["true"]}));
    wait_manifest(&desk, other, |manifest| {
        manifest["kind"] == json!("ok") && manifest["start"] == json!(false)
    })
    .await;
    let project = desk.project_view_for(desk.id).await;
    assert_eq!(project["manifest"]["start"], json!(true), "{project}");
    let _ = release.send(());
    wait_manifest(&desk, desk.id, |manifest| {
        manifest["kind"] == json!("ok") && manifest["start"] == json!(false)
    })
    .await;
}

async fn wait_server_state(desk: &Desk, id: SpaceId, state: &str) -> Value {
    wait_until(
        || async {
            let project = desk.project_view_for(id).await;
            (project["job"].is_null() && project["server"]["state"] == json!(state))
                .then_some(project)
        },
        Duration::from_secs(20),
    )
    .await
}

#[tokio::test]
async fn the_server_watcher_notices_a_server_that_exits_by_itself() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.set_limits(Limits {
        idle_suspend_minutes: 1,
        ..Limits::default()
    });
    write_manifest_at(&desk.host, json!({"start": "exec sleep 0.6"}));
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null()
                && project["ready"] == json!(true)
                && project["server"]["state"] == json!("running"))
            .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = wait_server_state(&desk, desk.id, "exited").await;
    assert_eq!(project["failure"], json!(null), "{project}");
}

#[tokio::test]
async fn the_server_watcher_does_not_stop_the_idle_pause() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.set_limits(Limits {
        idle_suspend_minutes: 1,
        ..Limits::default()
    });
    write_manifest_at(&desk.host, json!({"start": "exec sleep 30"}));
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null()
                && project["ready"] == json!(true)
                && project["server"]["state"] == json!("running"))
            .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    // The server watcher must not stop the server; give a watcher round time to show.
    tokio::time::sleep(Duration::from_millis(5200)).await;
    let project = desk.project_view().await;
    assert_eq!(project["server"]["state"], json!("running"), "{project}");
    desk.harness.clock.advance(2 * 60_000);
    let now = desk.harness.clock.now();
    desk.harness.hub.tick(now).await;
    let status = wait_until(
        || async {
            let response = desk.harness.op("GET", "/v1/operator/snapshot", "").await;
            let snapshot = response.json();
            let status = snapshot["snapshot"]["spaces"]
                .as_array()
                .and_then(|spaces| {
                    spaces
                        .iter()
                        .find(|space| space["id"] == json!(desk.id.to_string()))
                })
                .map(|space| space["status"].clone());
            status.filter(|status| {
                status["kind"] == json!("suspended") && status["why"] == json!("idle")
            })
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(status["kind"], json!("suspended"), "{status}");
}
