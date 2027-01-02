use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{self, expect_error, setup};

#[tokio::test]
async fn first_sync_copies_project_and_answers_its_numbers() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("hello.txt", b"hello\n");
    desk.host_write("src/lib.rs", b"pub fn x() {}\n");
    desk.host_write("run.sh", b"#!/bin/sh\necho hi\n");
    support::set_mode(&desk.host.join("run.sh"), 0o755);

    let result = desk.sync_ok().await;
    assert_eq!(result["path"], json!("/workspace"));
    assert_eq!(result["files"], json!(3));
    assert_eq!(result["bytes"], json!(38));
    assert_eq!(result["changed"], json!(3));
    assert_eq!(result["removed"], json!(0));
    assert_eq!(result["skippedSecrets"], json!([]));
    assert_eq!(result["skippedLinks"], json!(0));

    assert_eq!(desk.guest_read("hello.txt"), b"hello\n");
    assert_eq!(desk.guest_read("src/lib.rs"), b"pub fn x() {}\n");
    assert_eq!(desk.guest_read("run.sh"), b"#!/bin/sh\necho hi\n");
    assert_eq!(support::mode_of(&desk.guest_path("run.sh")), 0o755);
    assert_eq!(support::mode_of(&desk.guest_path("hello.txt")), 0o644);
    assert!(!desk.guest_path(".pasokon/stage-0000000000000000").exists());
    assert_eq!(
        desk.synced(),
        json!({
            "version": 1,
            "source": support::workspace_id_source("ws-1"),
            "state": "done",
            "files": ["hello.txt", "run.sh", "src/lib.rs"]
        })
    );
}

#[tokio::test]
async fn no_change_uploads_no_parts_and_changes_nothing() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"alpha");
    desk.host_write("dir/b.txt", b"beta");
    desk.sync_ok().await;
    let before_uploaded = desk.fake.uploaded_paths().len();
    let before_mtime = std::fs::metadata(desk.guest_path("a.txt"))
        .expect("meta")
        .modified()
        .expect("mtime");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(2));
    assert_eq!(result["bytes"], json!(9));
    assert_eq!(result["changed"], json!(0));
    assert_eq!(result["removed"], json!(0));
    let uploaded = desk.fake.uploaded_paths();
    assert!(
        uploaded[before_uploaded..]
            .iter()
            .all(|path| !path.contains("/parts/")),
        "second sync uploaded parts: {uploaded:?}"
    );
    assert!(
        uploaded[before_uploaded..]
            .iter()
            .all(|path| path.ends_with("/list.json"))
    );
    let after_mtime = std::fs::metadata(desk.guest_path("a.txt"))
        .expect("meta")
        .modified()
        .expect("mtime");
    assert_eq!(before_mtime, after_mtime);
}

#[tokio::test]
async fn one_changed_file_is_written_and_one_removed_file_is_taken_away() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"one");
    desk.host_write("dir/b.txt", b"two");
    desk.host_write("keep.txt", b"keep");
    desk.sync_ok().await;

    desk.host_write("a.txt", b"ONE");
    let result = desk.sync_ok().await;
    assert_eq!(result["changed"], json!(1));
    assert_eq!(result["removed"], json!(0));
    assert_eq!(desk.guest_read("a.txt"), b"ONE");
    assert_eq!(desk.guest_read("dir/b.txt"), b"two");
    assert!(
        desk.fake
            .uploaded_paths()
            .iter()
            .any(|path| path.contains("/parts/"))
    );

    desk.host_remove("dir/b.txt");
    let result = desk.sync_ok().await;
    assert_eq!(result["changed"], json!(0));
    assert_eq!(result["removed"], json!(1));
    assert_eq!(result["files"], json!(2));
    assert!(!desk.guest_exists("dir/b.txt"));
    assert!(!desk.guest_exists("dir"), "empty parent folder removed");
    assert_eq!(desk.guest_read("keep.txt"), b"keep");
}

#[tokio::test]
async fn a_file_becoming_a_folder_and_back_works() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("thing", b"file");
    desk.sync_ok().await;
    assert_eq!(desk.guest_read("thing"), b"file");

    desk.host_remove("thing");
    desk.host_write("thing/child.txt", b"child");
    let result = desk.sync_ok().await;
    assert_eq!(result["changed"], json!(1));
    assert_eq!(result["removed"], json!(1));
    assert_eq!(desk.guest_read("thing/child.txt"), b"child");
    assert!(desk.guest_path("thing").is_dir());

    std::fs::remove_dir_all(desk.host.join("thing")).expect("remove folder");
    desk.host_write("thing", b"file again");
    let result = desk.sync_ok().await;
    assert_eq!(result["changed"], json!(1));
    assert_eq!(result["removed"], json!(1));
    assert_eq!(desk.guest_read("thing"), b"file again");
    assert!(desk.guest_path("thing").is_file());
    assert_eq!(desk.synced()["files"], json!(["thing"]));
}

#[tokio::test]
async fn the_owner_execute_bit_follows_changes_both_ways() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write_mode("run.sh", b"#!/bin/sh\n", 0o755);
    desk.sync_ok().await;
    assert_eq!(support::mode_of(&desk.guest_path("run.sh")), 0o755);

    support::set_mode(&desk.host.join("run.sh"), 0o644);
    let result = desk.sync_ok().await;
    assert_eq!(result["changed"], json!(1));
    assert_eq!(support::mode_of(&desk.guest_path("run.sh")), 0o644);

    support::set_mode(&desk.host.join("run.sh"), 0o755);
    let result = desk.sync_ok().await;
    assert_eq!(result["changed"], json!(1));
    assert_eq!(support::mode_of(&desk.guest_path("run.sh")), 0o755);
}

#[tokio::test]
async fn node_modules_and_new_computer_files_stay_while_tracked_changes_are_overwritten() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("node_modules/pkg/index.js", b"module");
    desk.host_write("target/out.bin", b"built");
    desk.host_write("dir/b.txt", b"beta");
    desk.host_write("a.txt", b"alpha");
    desk.sync_ok().await;
    assert!(!desk.guest_exists("node_modules"));
    assert!(!desk.guest_exists("target"));

    std::fs::create_dir_all(desk.guest_path("newdir")).expect("guest newdir");
    std::fs::write(desk.guest_path("newdir/keep.txt"), b"keep me").expect("guest file");
    std::fs::write(desk.guest_path("dir/made.txt"), b"made in computer").expect("guest file");
    std::fs::write(desk.guest_path("a.txt"), b"tampered").expect("tamper");
    desk.host_remove("dir/b.txt");
    let result = desk.sync_ok().await;
    assert_eq!(result["changed"], json!(1));
    assert_eq!(result["removed"], json!(1));
    assert_eq!(desk.guest_read("a.txt"), b"alpha");
    assert_eq!(desk.guest_read("newdir/keep.txt"), b"keep me");
    assert_eq!(desk.guest_read("dir/made.txt"), b"made in computer");
    assert!(!desk.guest_exists("dir/b.txt"));
}

#[tokio::test]
async fn another_source_empties_the_workspace_except_pasokon() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("old.txt", b"old");
    desk.sync_ok().await;
    std::fs::write(desk.guest_path("untracked.txt"), b"untracked").expect("untracked");
    let (other, other_host) = desk.add_space("Other", "ws-2").await;
    std::fs::write(other_host.join("new.txt"), b"new").expect("new file");
    let result = desk.sync_ok_for(other, "agent-a").await;
    assert_eq!(result["files"], json!(1));
    assert_eq!(result["changed"], json!(1));
    assert_eq!(result["removed"], json!(1));
    assert_eq!(result["bytes"], json!(3));
    assert!(!desk.guest_exists("old.txt"));
    assert!(!desk.guest_exists("untracked.txt"));
    assert_eq!(desk.guest_read("new.txt"), b"new");
    assert_eq!(
        desk.synced(),
        json!({
            "version": 1,
            "source": support::workspace_id_source("ws-2"),
            "state": "done",
            "files": ["new.txt"]
        })
    );
}

#[tokio::test]
async fn arguments_must_be_an_empty_object() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let response = desk
        .harness
        .tool_id("project_sync", desk.id, json!({"x": 1}))
        .await;
    expect_error(&response, 400, "invalid_input", "The request is not valid.");
    assert_eq!(desk.fake.starts(), 0);
}
