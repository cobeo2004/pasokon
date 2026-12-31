use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::json;

use super::http;
use super::support::calls::{body, tree, workspace};
use super::support::{assert_json, error_body, wait_until};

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
    let watchdog_fifo = fifo_path.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4));
        let _ = std::fs::OpenOptions::new().write(true).open(watchdog_fifo);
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
}

#[tokio::test]
async fn copy_in_refuses_a_parent_folder_swapped_for_a_link() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "p/ws");
    let other = workspace(&harness, "other");
    let id = harness.create_bound("Desk", &ws).await;
    std::fs::write(ws.join("f"), b"inside").expect("inside");
    std::fs::create_dir_all(other.join("ws")).expect("other workspace");
    std::fs::write(other.join("ws/f"), b"SECRET-OUTSIDE").expect("outside file");
    let base = ws.parent().expect("workspace parent").to_path_buf();
    let moved = base.with_file_name("p-old");
    let hook_other = other.clone();
    harness
        .server
        .set_host_open_hook(&ws.join("f").to_string_lossy(), move || {
            let _ = std::fs::rename(&base, &moved);
            let _ = std::os::unix::fs::symlink(&hook_other, &base);
        });
    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "f", "to": "/home/cua/parent-swap"}),
        )
        .await;
    refused(&response);
    assert_eq!(harness.mock.state.file("/home/cua/parent-swap"), None);
    assert_eq!(
        harness
            .mock
            .state
            .observed
            .write_file_streams
            .load(Ordering::Relaxed),
        0
    );
}

#[tokio::test]
async fn copy_in_caller_leaves_during_host_read_does_not_upload() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    std::fs::write(ws.join("f"), b"new").expect("host file");
    let entered = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&entered);
    harness
        .server
        .set_host_open_hook(&ws.join("f").to_string_lossy(), move || {
            flag.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(400));
        });
    let payload = body(
        &id.to_string(),
        "agent-a",
        json!({"from": "f", "to": "/home/cua/caller-gone"}),
    );
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/fs_copy_in",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    wait_until(
        move || {
            let entered = Arc::clone(&entered);
            async move { entered.load(Ordering::SeqCst).then_some(()) }
        },
        Duration::from_secs(3),
    )
    .await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(harness.mock.state.file("/home/cua/caller-gone"), None);
    assert_eq!(
        harness
            .mock
            .state
            .observed
            .write_file_streams
            .load(Ordering::Relaxed),
        0
    );
}

#[tokio::test]
async fn copy_out_without_hard_links_writes_the_file_whole_and_never_replaces() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    let bytes = b"whole bytes without hard links".to_vec();
    harness
        .mock
        .state
        .put_file("/home/cua/whole.bin", bytes.clone());
    let target = ws.join("deep/whole.bin");
    harness
        .server
        .set_host_link_notsup_hook(&target.to_string_lossy());
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/whole.bin", "to": "deep/whole.bin"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": bytes.len()}}));
    assert_eq!(std::fs::read(&target).expect("whole file"), bytes);
    assert_eq!(
        std::fs::metadata(&target)
            .expect("mode")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        tree(&ws),
        vec!["deep".to_string(), "deep/whole.bin".to_string()]
    );

    let existing = ws.join("existing.bin");
    harness
        .mock
        .state
        .put_file("/home/cua/other.bin", b"from desktop".to_vec());
    let hook_existing = existing.clone();
    harness
        .server
        .set_host_write_hook(&existing.to_string_lossy(), move || {
            let _ = std::fs::write(&hook_existing, b"other");
        });
    harness
        .server
        .set_host_link_notsup_hook(&existing.to_string_lossy());
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/other.bin", "to": "existing.bin"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", ALREADY));
    assert_eq!(std::fs::read(&existing).expect("existing stays"), b"other");
    assert_eq!(
        tree(&ws),
        vec![
            "deep".to_string(),
            "deep/whole.bin".to_string(),
            "existing.bin".to_string(),
        ]
    );
}
