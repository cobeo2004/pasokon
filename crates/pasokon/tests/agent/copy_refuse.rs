use std::os::unix::fs::PermissionsExt;

use serde_json::json;

use super::support::calls::{tree, workspace};
use super::support::{assert_json, error_body};

const OUTSIDE: &str = "That path is outside the workspace.";
const LOCAL_IO: &str = "This Mac could not read or write that file.";

fn refused(response: &super::http::Response) {
    assert_json(response, 403, &error_body("path_not_allowed", OUTSIDE));
}

#[tokio::test]
async fn copy_out_to_links_is_refused() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    let outside = workspace(&harness, "outside");
    harness
        .mock
        .state
        .put_file("/home/cua/ok.bin", b"ok".to_vec());
    std::fs::create_dir_all(ws.join("real")).expect("real folder");
    std::fs::write(ws.join("inside.txt"), b"inside").expect("inside");
    std::os::unix::fs::symlink(outside.join("missing"), ws.join("dangling")).expect("dangling");
    std::os::unix::fs::symlink(ws.join("inside.txt"), ws.join("link")).expect("link");
    std::os::unix::fs::symlink(ws.join("real"), ws.join("linkdir")).expect("folder link");

    for target in ["dangling", "link", "linkdir/out.txt"] {
        let response = harness
            .tool_id(
                "fs_copy_out",
                id,
                json!({"from": "/home/cua/ok.bin", "to": target}),
            )
            .await;
        refused(&response);
    }
    assert_eq!(tree(&ws.join("real")), Vec::<String>::new());
    assert!(
        std::fs::read_dir(&outside)
            .expect("outside entries")
            .next()
            .is_none()
    );
}

#[tokio::test]
async fn copy_out_folder_without_write_permission_and_new_file_mode() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness
        .mock
        .state
        .put_file("/home/cua/out.bin", b"bytes".to_vec());
    let locked = ws.join("locked");
    std::fs::create_dir_all(&locked).expect("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).expect("chmod");
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/out.bin", "to": "locked/out.txt"}),
        )
        .await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).expect("restore");
    assert_json(&response, 500, &error_body("backend_failed", LOCAL_IO));
    assert_eq!(tree(&locked), Vec::<String>::new());

    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/out.bin", "to": "mode.bin"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 5}}));
    let mode = std::fs::metadata(ws.join("mode.bin"))
        .expect("mode meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}
