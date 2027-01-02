use std::time::Duration;

use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{expect_error, expect_sync_failed, setup};

#[tokio::test]
async fn a_space_without_a_workspace_has_no_project_to_copy() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let bare = desk.harness.create_space("Bare").await;
    let response = desk.harness.tool_id("project_sync", bare, json!({})).await;
    expect_error(
        &response,
        403,
        "path_not_allowed",
        "This computer has no workspace yet. Ask the person to press Sync in Pasokon.",
    );
    assert_eq!(desk.fake.starts(), 0);
}

#[tokio::test]
async fn foreign_content_in_workspace_is_refused_and_untouched() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    std::fs::write(desk.guest_path("foreign.txt"), b"mine").expect("foreign");
    std::fs::create_dir_all(desk.guest_path("foreign-dir")).expect("foreign dir");
    std::fs::write(desk.guest_path("foreign-dir/x"), b"x").expect("foreign x");
    let before = desk.snapshot();
    let response = desk.sync().await;
    expect_sync_failed(
        &response,
        "/workspace on this computer holds files that did not come from a sync. Move them away first.",
    );
    // The refused sync must not write to the workspace; give a stray write time to show.
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(desk.snapshot(), before);
    assert!(!desk.guest_exists(".pasokon"));
}

#[tokio::test]
async fn a_workspace_that_is_a_link_or_a_file_is_no_folder() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let guest = desk.guest.clone();
    std::fs::remove_dir_all(&guest).expect("remove root");
    let target = desk.harness.dir.path().join("real-dir");
    std::fs::create_dir_all(&target).expect("target");
    std::fs::write(target.join("keep.txt"), b"keep").expect("keep");
    std::os::unix::fs::symlink(&target, &guest).expect("symlink root");
    let before = super::support::snapshot(&target);
    desk.host_write("a.txt", b"a");
    let response = desk.sync().await;
    expect_sync_failed(&response, "/workspace could not be made on this computer.");
    assert_eq!(super::support::snapshot(&target), before);
    assert!(
        std::fs::symlink_metadata(&guest)
            .expect("root meta")
            .file_type()
            .is_symlink()
    );

    let desk = setup().await;
    let guest = desk.guest.clone();
    std::fs::remove_dir_all(&guest).expect("remove root");
    std::fs::write(&guest, b"plain file").expect("file root");
    desk.host_write("a.txt", b"a");
    let response = desk.sync().await;
    expect_sync_failed(&response, "/workspace could not be made on this computer.");
    assert_eq!(std::fs::read(&guest).expect("root file"), b"plain file");
}

#[tokio::test]
async fn missing_workspace_is_made() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    std::fs::remove_dir_all(&desk.guest).expect("remove root");
    desk.host_write("a.txt", b"a");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(1));
    assert_eq!(desk.guest_read("a.txt"), b"a");
}

#[tokio::test]
async fn guest_error_codes_become_fixed_messages() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let cases = [
        (
            "no_folder",
            500,
            "sync_failed",
            "/workspace could not be made on this computer.",
        ),
        (
            "not_ours",
            500,
            "sync_failed",
            "/workspace on this computer holds files that did not come from a sync. Move them away first.",
        ),
        ("busy", 409, "space_busy", "The space is busy."),
        (
            "damaged",
            500,
            "sync_failed",
            "The copy arrived damaged. Try again.",
        ),
        (
            "disk_full",
            500,
            "sync_failed",
            "The computer's disk is full.",
        ),
        (
            "unknown-code",
            500,
            "backend_failed",
            "The desktop could not do that.",
        ),
    ];
    for (code, status, expected_code, message) in cases {
        desk.fake
            .answer_op("begin", json!({"ok": false, "error": code}));
        let response = desk.sync().await;
        expect_error(&response, status, expected_code, message);
    }
}
