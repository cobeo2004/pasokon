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

#[tokio::test]
async fn a_persons_sync_shows_checking_then_copying_progress_in_the_snapshot() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    desk.host_write("b.txt", b"bb");
    let mut list_hold = desk.fake.hold_upload("list.json");
    let mut parts_hold = desk.fake.hold_upload("parts/");
    let response = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(response.status, 200, "{}", response.text());
    assert_eq!(response.text(), "{}");
    list_hold.wait_entered().await;
    let project = desk.project_view().await;
    assert_eq!(project["job"]["step"], json!("checking"), "{project}");
    assert_eq!(project["job"]["by"], json!("person"), "{project}");
    assert_eq!(project["job"]["done"], json!(null), "{project}");
    assert_eq!(project["job"]["total"], json!(null), "{project}");
    assert_eq!(project["job"]["startedAt"], json!(1_000_000), "{project}");
    list_hold.release();
    parts_hold.wait_entered().await;
    let project = desk.project_view().await;
    assert_eq!(project["job"]["step"], json!("copying"), "{project}");
    assert_eq!(project["job"]["done"], json!(0), "{project}");
    assert_eq!(project["job"]["total"], json!(2), "{project}");
    parts_hold.release();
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
    assert_eq!(project["synced"]["files"], json!(2), "{project}");
    assert_eq!(project["synced"]["bytes"], json!(3), "{project}");
    assert_eq!(project["synced"]["workspace"]["name"], json!("Workspace"));
    assert!(project["synced"]["workspace"].get("path").is_none());
    assert_eq!(project["ready"], json!(false));
    assert_eq!(project["failure"], json!(null));
    assert_eq!(
        desk.project_output().await.json(),
        json!({"lines": [], "truncated": false})
    );
}

#[tokio::test]
async fn an_agents_start_shows_checking_then_starting_in_the_snapshot() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let port = free_port();
    write_manifest(
        &desk,
        json!({
            "start": format!("python3 -m http.server {port} --bind 127.0.0.1"),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let sync = desk.project_run("sync", desk.workspace_json()).await;
    assert_eq!(sync.status, 200, "{}", sync.text());
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["job"].is_null() && project["synced"]["workspace"]["id"] == json!("ws-1"))
                .then_some(())
        },
        Duration::from_secs(20),
    )
    .await;

    let mut holds = desk.fake.hold_op("holds");
    let mut start_hold = desk.fake.hold_start(SERVER_TAG);
    let task = desk.spawn_tool("project_start", "agent-a");
    tokio::time::timeout(Duration::from_secs(20), holds.wait_entered())
        .await
        .expect("holds step entered");
    let project = desk.project_view().await;
    assert_eq!(project["job"]["step"], json!("checking"), "{project}");
    assert_eq!(project["job"]["by"], json!("agent"), "{project}");
    assert_eq!(project["job"]["done"], json!(null), "{project}");
    assert_eq!(project["job"]["total"], json!(null), "{project}");
    holds.release();
    tokio::time::timeout(Duration::from_secs(20), start_hold.wait_entered())
        .await
        .expect("server start entered");
    let project = desk.project_view().await;
    assert_eq!(project["job"]["step"], json!("starting"), "{project}");
    assert_eq!(project["job"]["by"], json!("agent"), "{project}");
    start_hold.release();
    let response = task.await.expect("tool task");
    assert_eq!(response.status, 200, "{}", response.text());
    let result = response.json()["result"].clone();
    assert_eq!(result["ok"], json!(true), "{result}");
    wait_until(
        || async {
            let project = desk.project_view().await;
            project["job"].is_null().then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = desk.project_view().await;
    assert_eq!(project["failure"], json!(null), "{project}");
    assert_eq!(project["server"]["state"], json!("running"), "{project}");
    assert_eq!(
        project["server"]["url"],
        json!(format!("http://127.0.0.1:{port}/")),
        "{project}"
    );
    assert_eq!(project["job"], json!(null), "{project}");
}
