use std::time::Duration;

use pasokon::backend::SpaceBackend;
use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{Desk, setup};
use crate::support::wait_until;

fn write_manifest(desk: &Desk, value: Value) {
    desk.host_write(
        ".pasokon.json",
        &serde_json::to_vec(&value).expect("manifest"),
    );
}

async fn wait_server(desk: &Desk, state: &str) -> Value {
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null()
                && project["ready"] == json!(true)
                && project["server"]["state"] == json!(state))
            .then_some(project)
        },
        Duration::from_secs(20),
    )
    .await
}

async fn start_sleeping_server(desk: &Desk) {
    write_manifest(desk, json!({"start": "exec sleep 30"}));
    let response = desk.project_run("setup", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    wait_server(desk, "running").await;
}

#[tokio::test]
async fn a_restarted_computer_clears_its_server_and_a_stopped_one_hides_it() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    start_sleeping_server(&desk).await;
    desk.harness
        .hub
        .restart(desk.id)
        .await
        .expect("restart starts")
        .wait()
        .await
        .expect("restart finishes");
    let project = desk.project_view().await;
    assert!(project["server"].is_null(), "{project}");

    let desk = setup().await;
    start_sleeping_server(&desk).await;
    SpaceBackend::stop(&desk.harness.fake, desk.id)
        .await
        .expect("backend stop");
    desk.harness.hub.refresh().await;
    let project = wait_until(
        || async {
            let project = desk.project_view().await;
            project["server"].is_null().then_some(project)
        },
        Duration::from_secs(20),
    )
    .await;
    assert!(project["server"].is_null(), "{project}");
}

async fn stop_between_watcher_answer_and_apply(desk: &Desk, by_person: bool) {
    start_sleeping_server(desk).await;
    let mut hold = desk.fake.hold_list();
    tokio::time::timeout(Duration::from_secs(20), hold.wait_entered())
        .await
        .expect("the server watcher listed");
    if by_person {
        let response = desk.project_run("stop", json!(null)).await;
        assert_eq!(response.status, 200, "{}", response.text());
    } else {
        let response = desk.tool("project_stop").await;
        assert_eq!(response.status, 200, "{}", response.text());
    }
    let project = wait_until(
        || async {
            let project = desk.project_view().await;
            (project["server"]["state"] == json!("exited")).then_some(project)
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(project["server"]["state"], json!("exited"), "{project}");
    hold.release();
    // The old watcher answer must not overwrite the stop; give it time to show.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let project = desk.project_view().await;
    assert_eq!(
        project["server"]["state"],
        json!("exited"),
        "the old watcher answer overwrote the stop: {project}"
    );
}

#[tokio::test]
async fn the_server_watcher_drops_an_old_answer_after_a_persons_stop() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    stop_between_watcher_answer_and_apply(&desk, true).await;
}

#[tokio::test]
async fn the_server_watcher_drops_an_old_answer_after_an_agents_stop() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    stop_between_watcher_answer_and_apply(&desk, false).await;
}
