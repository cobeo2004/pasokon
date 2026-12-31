use serde_json::json;

use super::support::{assert_json, error_body};

const INVALID: &str = "The request is not valid.";
const NO_FILE: &str = "There is no such file or folder on the desktop.";
const IS_FOLDER: &str = "That is a folder.";

#[tokio::test]
async fn fs_errors_and_guest_path_checks_use_fixed_sentences() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let response = harness
        .tool_id("fs_read", id, json!({"path": "/home/cua/missing.txt"}))
        .await;
    assert_json(&response, 400, &error_body("invalid_input", NO_FILE));
    let response = harness
        .tool_id("fs_list", id, json!({"path": "/home/cua/missing"}))
        .await;
    assert_json(&response, 400, &error_body("invalid_input", NO_FILE));
    let response = harness
        .tool_id("fs_list", id, json!({"path": "/home/cua/not-a-folder"}))
        .await;
    assert_json(&response, 400, &error_body("invalid_input", NO_FILE));
    harness
        .mock
        .state
        .put_file("/home/cua/plain.txt", b"x".to_vec());
    let response = harness
        .tool_id("fs_list", id, json!({"path": "/home/cua/plain.txt"}))
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "That is not a folder."),
    );
    let folder = harness
        .client
        .make_dir("/home/cua/folder")
        .await
        .expect("make dir");
    assert_eq!(folder.name, "folder");
    let response = harness
        .tool_id("fs_read", id, json!({"path": "/home/cua/folder"}))
        .await;
    assert_json(&response, 400, &error_body("invalid_input", IS_FOLDER));
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/x", "content": "x", "encoding": "utf16"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
    let response = harness
        .tool_id(
            "fs_write",
            id,
            json!({"path": "/home/cua/x", "content": "!!!", "encoding": "base64"}),
        )
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));

    let before = harness
        .mock
        .state
        .observed
        .fs_run_as
        .lock()
        .expect("lock")
        .len();
    let too_long = format!("/{}", "p".repeat(4_096));
    for args in [
        json!({"path": "relative.txt"}),
        json!({"path": ""}),
        json!({"path": "/home/cua/\u{0}x"}),
        json!({"path": too_long}),
    ] {
        let response = harness.tool_id("fs_read", id, args).await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }
    for args in [
        json!({"path": "relative.txt"}),
        json!({"path": "/home/cua/x", "content": "x", "extra": 1}),
        json!({"content": "x"}),
    ] {
        let response = harness.tool_id("fs_write", id, args).await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }
    for name in ["fs_list"] {
        let response = harness
            .tool_id(name, id, json!({"path": "/home/cua/\u{0}x"}))
            .await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }
    assert_eq!(
        harness
            .mock
            .state
            .observed
            .fs_run_as
            .lock()
            .expect("lock")
            .len(),
        before,
        "invalid paths never reach the desktop"
    );
}
