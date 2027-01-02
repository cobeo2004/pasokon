use std::time::Duration;

use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{expect_sync_failed, setup};

#[tokio::test]
async fn a_file_changed_during_packing_retries_once_and_succeeds() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"one");
    desk.host_write("b.txt", b"two");
    let host_a = desk.host.join("a.txt");
    desk.fake.on_op("compare", move || {
        std::fs::write(&host_a, b"changed").expect("change host file");
    });
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(2));
    assert_eq!(result["changed"], json!(2));
    assert_eq!(desk.guest_read("a.txt"), b"changed");
    assert_eq!(desk.guest_read("b.txt"), b"two");
    let compares = desk
        .fake
        .requests()
        .iter()
        .filter(|request| request["op"] == json!("compare"))
        .count();
    assert_eq!(compares, 2, "one retry");
    crate::support::wait_until(
        || async { no_stage_left(&desk).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}

#[tokio::test]
async fn a_file_changed_twice_is_sync_failed_after_one_retry() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"old");
    desk.host_write("b.txt", b"two");
    desk.sync_ok().await;
    desk.host_write("a.txt", b"one");
    let before = desk.snapshot();
    let compares_before = desk
        .fake
        .requests()
        .iter()
        .filter(|request| request["op"] == json!("compare"))
        .count();
    let host_a = desk.host.join("a.txt");
    desk.fake.on_op("compare", move || {
        std::fs::write(&host_a, b"change1").expect("first change");
    });
    let host_b = desk.host.join("a.txt");
    desk.fake.on_op("compare", move || {
        std::fs::write(&host_b, b"change2").expect("second change");
    });
    let response = desk.sync().await;
    expect_sync_failed(
        &response,
        "The project kept changing while it was copied. Try again.",
    );
    crate::support::wait_until(
        || async { (no_stage_left(&desk) && desk.snapshot() == before).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(desk.snapshot(), before);
    let compares = desk
        .fake
        .requests()
        .iter()
        .filter(|request| request["op"] == json!("compare"))
        .count()
        - compares_before;
    assert_eq!(compares, 2);
}

#[tokio::test]
async fn a_file_vanished_between_scan_and_listing_is_a_change() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    desk.host_write("b.txt", b"b");
    let host_a = desk.host.join("a.txt");
    let key = host_a.to_str().expect("utf8").to_string();
    desk.harness.server.set_host_open_hook(&key, move || {
        let _ = std::fs::remove_file(&host_a);
    });
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(1));
    assert_eq!(desk.guest_read("b.txt"), b"b");
    assert!(!desk.guest_exists("a.txt"));
    let compares = desk
        .fake
        .requests()
        .iter()
        .filter(|request| request["op"] == json!("compare"))
        .count();
    assert_eq!(compares, 1, "the vanished file caused a fresh scan");
}

#[tokio::test]
async fn a_killed_commit_state_is_repaired_by_the_next_sync() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"old");
    desk.host_write("b.txt", b"keep");
    desk.sync_ok().await;
    desk.host_write("a.txt", b"new");
    desk.host_remove("b.txt");
    desk.host_write("c.txt", b"added");
    std::fs::write(desk.guest_path("a.txt"), b"new").expect("partial place");
    std::fs::write(
        desk.guest_path(".pasokon/synced.json"),
        serde_json::to_vec(&json!({
            "version": 1,
            "source": support_source(),
            "state": "applying",
            "files": ["a.txt", "b.txt", "c.txt"]
        }))
        .expect("json"),
    )
    .expect("applying state");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(2));
    assert_eq!(result["changed"], json!(1));
    assert_eq!(result["removed"], json!(1));
    assert_eq!(desk.guest_read("a.txt"), b"new");
    assert_eq!(desk.guest_read("c.txt"), b"added");
    assert!(!desk.guest_exists("b.txt"));
    assert_eq!(
        desk.synced(),
        json!({
            "version": 1,
            "source": support_source(),
            "state": "done",
            "files": ["a.txt", "c.txt"]
        })
    );
}

fn support_source() -> String {
    super::support::workspace_id_source("ws-1")
}

fn no_stage_left(desk: &super::support::Desk) -> bool {
    let Ok(entries) = std::fs::read_dir(desk.guest_path(".pasokon")) else {
        return true;
    };
    entries
        .flatten()
        .all(|entry| !entry.file_name().to_string_lossy().starts_with("stage-"))
}
