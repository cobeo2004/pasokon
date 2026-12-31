use std::path::PathBuf;

use pasokon_core::Limits;
use serde_json::json;

use super::results::check_result;
use super::support::{Harness, assert_json, error_body};

const TOO_LARGE: &str = "The file is too large.";

fn workspace(harness: &Harness, name: &str) -> PathBuf {
    let path = harness.dir.path().join(name);
    std::fs::create_dir_all(&path).expect("workspace dir");
    std::fs::canonicalize(&path).expect("canonical workspace")
}

fn set_limit(harness: &Harness, bytes: u64) {
    harness
        .hub
        .set_limits(Limits {
            max_file_bytes: bytes,
            ..Limits::default()
        })
        .expect("set limits");
}

#[tokio::test]
async fn copy_in_and_out_move_bytes_and_create_folders() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    let bytes = b"copy in bytes \x00\xff".to_vec();
    std::fs::create_dir_all(ws.join("from")).expect("from dir");
    std::fs::write(ws.join("from/file.bin"), &bytes).expect("host file");

    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "from/file.bin", "to": "/home/cua/in/copied.bin"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": bytes.len()}}));
    check_result("fs_copy_in", &response.json()["result"]);
    assert_eq!(
        harness.mock.state.file("/home/cua/in/copied.bin"),
        Some(bytes.clone())
    );
    assert_eq!(
        harness.mock.state.file_owner("/home/cua/in/copied.bin"),
        Some("cua".to_string())
    );
    assert_eq!(
        harness
            .mock
            .state
            .sudo_runs
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );

    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": ws.join("from/file.bin").to_string_lossy(), "to": "/home/cua/copied2.bin"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": bytes.len()}}));
    assert_eq!(
        harness.mock.state.file("/home/cua/copied2.bin"),
        Some(bytes.clone())
    );

    harness
        .mock
        .state
        .put_file("/home/cua/out/source.txt", b"copy out bytes".to_vec());
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/out/source.txt", "to": "nested/out.txt"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 14}}));
    check_result("fs_copy_out", &response.json()["result"]);
    assert_eq!(
        std::fs::read(ws.join("nested/out.txt")).expect("host out"),
        b"copy out bytes"
    );
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/out/source.txt", "to": ws.join("abs.txt").to_string_lossy()}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 14}}));
    assert_eq!(
        std::fs::read(ws.join("abs.txt")).expect("host abs"),
        b"copy out bytes"
    );
}

#[tokio::test]
async fn copy_limits_hold_inside_and_outside() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    set_limit(&harness, 10);
    std::fs::write(ws.join("ten.bin"), vec![7u8; 10]).expect("ten");
    std::fs::write(ws.join("eleven.bin"), vec![7u8; 11]).expect("eleven");
    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "ten.bin", "to": "/home/cua/ten.bin"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 10}}));
    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "eleven.bin", "to": "/home/cua/eleven.bin"}),
        )
        .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
    assert_eq!(harness.mock.state.file("/home/cua/eleven.bin"), None);

    harness
        .mock
        .state
        .put_file("/home/cua/ten.bin", vec![8u8; 10]);
    harness
        .mock
        .state
        .put_file("/home/cua/eleven.bin", vec![8u8; 11]);
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/ten.bin", "to": "out-ten.bin"}),
        )
        .await;
    assert_json(&response, 200, &json!({"result": {"size": 10}}));
    assert_eq!(
        std::fs::read(ws.join("out-ten.bin"))
            .expect("out ten")
            .len(),
        10
    );
    let response = harness
        .tool_id(
            "fs_copy_out",
            id,
            json!({"from": "/home/cua/eleven.bin", "to": "out-eleven.bin"}),
        )
        .await;
    assert_json(&response, 413, &error_body("file_too_large", TOO_LARGE));
    assert!(!ws.join("out-eleven.bin").exists());
}
