use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;

use super::http;
use super::support::calls::{set_limit, tree, workspace};
use super::support::{assert_json, error_body};

const OUTSIDE: &str = "That path is outside the workspace.";
const ALREADY: &str = "There is already a file there.";

fn refused(response: &http::Response) {
    assert_json(response, 403, &error_body("path_not_allowed", OUTSIDE));
}

#[tokio::test]
async fn copy_in_swaps_at_the_seam_are_refused() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    let outside = workspace(&harness, "outside");
    std::fs::create_dir_all(ws.join("folder")).expect("folder");
    std::fs::write(ws.join("folder/file.txt"), b"inside").expect("inside");
    std::fs::write(outside.join("file.txt"), b"secret").expect("outside file");

    let hook_ws = ws.clone();
    let hook_out = outside.clone();
    harness
        .server
        .set_host_open_hook(&ws.join("folder/file.txt").to_string_lossy(), move || {
            let _ = std::fs::rename(hook_ws.join("folder"), hook_ws.join("real"));
            let _ = std::os::unix::fs::symlink(&hook_out, hook_ws.join("folder"));
        });
    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "folder/file.txt", "to": "/home/cua/swapped"}),
        )
        .await;
    refused(&response);

    let path = ws.join("file.txt");
    std::fs::write(&path, b"inside").expect("file");
    let hook_path = path.clone();
    let hook_out = outside.join("file.txt");
    harness
        .server
        .set_host_open_hook(&path.to_string_lossy(), move || {
            let _ = std::fs::remove_file(&hook_path);
            let _ = std::os::unix::fs::symlink(&hook_out, &hook_path);
        });
    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "file.txt", "to": "/home/cua/swapped2"}),
        )
        .await;
    refused(&response);

    let fifo_path = ws.join("fifo.txt");
    std::fs::write(&fifo_path, b"inside").expect("file");
    let hook_fifo = fifo_path.clone();
    harness
        .server
        .set_host_open_hook(&fifo_path.to_string_lossy(), move || {
            let _ = std::fs::remove_file(&hook_fifo);
            let _ = std::process::Command::new("mkfifo")
                .arg(&hook_fifo)
                .status();
        });
    let response = tokio::time::timeout(
        Duration::from_secs(3),
        harness.tool_id(
            "fs_copy_in",
            id,
            json!({"from": "fifo.txt", "to": "/home/cua/swapped3"}),
        ),
    )
    .await
    .expect("fifo must not block");
    refused(&response);
    assert_eq!(harness.mock.state.file("/home/cua/swapped"), None);
    assert_eq!(harness.mock.state.file("/home/cua/swapped2"), None);
    assert_eq!(harness.mock.state.file("/home/cua/swapped3"), None);
    assert_eq!(
        harness
            .mock
            .state
            .observed
            .write_file_streams
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
}

#[tokio::test]
async fn copy_in_through_a_link_inside_the_workspace_works() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    std::fs::write(ws.join("real.txt"), b"linked bytes").expect("real");
    std::os::unix::fs::symlink(ws.join("real.txt"), ws.join("link")).expect("link");
    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "link", "to": "/home/cua/linked.txt"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 12}}));
    assert_eq!(
        harness.mock.state.file("/home/cua/linked.txt"),
        Some(b"linked bytes".to_vec())
    );
}

#[tokio::test]
async fn copy_out_writes_into_the_open_folder_after_a_rename_at_the_seam() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    let outside = workspace(&harness, "outside");
    harness
        .mock
        .state
        .put_file("/home/cua/out.bin", b"new bytes".to_vec());
    let hook_ws = ws.clone();
    let hook_out = outside.clone();
    harness
        .server
        .set_host_write_hook(&ws.join("sub/out.txt").to_string_lossy(), move || {
            let _ = std::fs::rename(hook_ws.join("sub"), hook_ws.join("moved"));
            let _ = std::os::unix::fs::symlink(&hook_out, hook_ws.join("sub"));
        });
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/out.bin", "to": "sub/out.txt"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 9}}));
    assert_eq!(
        std::fs::read(ws.join("moved/out.txt")).expect("moved file"),
        b"new bytes"
    );
    assert!(
        std::fs::read_dir(&outside)
            .expect("outside entries")
            .next()
            .is_none(),
        "outside stays empty"
    );
    assert_eq!(tree(&ws.join("moved")), vec!["out.txt".to_string()]);
}

#[tokio::test]
async fn copy_out_linkat_existing_file_is_already_there_and_leaves_no_part() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness
        .mock
        .state
        .put_file("/home/cua/new.bin", b"from desktop".to_vec());
    let path = ws.join("out.txt");
    let hook_path = path.clone();
    harness
        .server
        .set_host_write_hook(&path.to_string_lossy(), move || {
            let _ = std::fs::write(&hook_path, b"other");
        });
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/new.bin", "to": "out.txt"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", ALREADY));
    assert_eq!(std::fs::read(&path).expect("other stays"), b"other");
    assert_eq!(tree(&ws), vec!["out.txt".to_string()]);
    let _ = set_limit;
    let _ = PathBuf::new();
}
