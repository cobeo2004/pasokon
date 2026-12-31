use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;

use super::http;
use super::support::{Harness, assert_json, error_body};

const INVALID: &str = "The request is not valid.";
const OUTSIDE: &str = "That path is outside the workspace.";

fn workspace(harness: &Harness, name: &str) -> PathBuf {
    let path = harness.dir.path().join(name);
    std::fs::create_dir_all(&path).expect("workspace dir");
    std::fs::canonicalize(&path).expect("canonical workspace")
}

fn refused(response: &http::Response) {
    assert_json(response, 403, &error_body("path_not_allowed", OUTSIDE));
}

#[tokio::test]
async fn host_paths_inside_the_workspace_only_are_allowed() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "work");
    let neighbour = workspace(&harness, "work-2");
    let outside = harness.dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("outside dir");
    std::fs::write(outside.join("secret.txt"), b"outside").expect("outside file");
    std::fs::write(neighbour.join("other.txt"), b"neighbour").expect("neighbour file");
    let id = harness.create_bound("Desk", &ws).await;
    std::fs::write(ws.join("inside.txt"), b"inside").expect("inside");
    std::os::unix::fs::symlink(outside.join("secret.txt"), ws.join("link")).expect("file link");
    std::os::unix::fs::symlink(&outside, ws.join("dirlink")).expect("dir link");

    let cases = [
        json!({"from": "../outside/secret.txt", "to": "/home/cua/x"}),
        json!({"from": "sub/../outside/secret.txt", "to": "/home/cua/x"}),
        json!({"from": outside.join("secret.txt").to_string_lossy(), "to": "/home/cua/x"}),
        json!({"from": neighbour.join("other.txt").to_string_lossy(), "to": "/home/cua/x"}),
        json!({"from": "link", "to": "/home/cua/x"}),
        json!({"from": "dirlink/secret.txt", "to": "/home/cua/x"}),
        json!({"from": "missing.txt", "to": "/home/cua/x"}),
    ];
    for args in cases {
        let response = harness.tool_id("fs_copy_in", id, args.clone()).await;
        refused(&response);
    }
    assert_eq!(harness.mock.state.file("/home/cua/x"), None);

    let out_cases = [
        json!({"from": "/home/cua/none", "to": "../outside/x.txt"}),
        json!({"from": "/home/cua/none", "to": neighbour.join("x.txt").to_string_lossy()}),
        json!({"from": "/home/cua/none", "to": "dirlink/x.txt"}),
        json!({"from": "/home/cua/none", "to": "link"}),
    ];
    for args in out_cases {
        let response = harness.tool_id("fs_copy_out", id, args).await;
        refused(&response);
    }
    assert!(!outside.join("x.txt").exists());

    let fifo = ws.join("fifo");
    let status = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo");
    assert!(status.success());
    let watchdog_fifo = fifo.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4));
        let _ = std::fs::OpenOptions::new().write(true).open(watchdog_fifo);
    });
    let response = tokio::time::timeout(
        Duration::from_secs(3),
        harness.tool_id(
            "fs_copy_in",
            id,
            json!({"from": "fifo", "to": "/home/cua/fifo"}),
        ),
    )
    .await
    .expect("fifo must not block");
    refused(&response);

    let standalone = harness.create_space("Standalone").await;
    let response = harness
        .tool_id(
            "fs_copy_in",
            standalone,
            json!({"from": "inside.txt", "to": "/home/cua/x"}),
        )
        .await;
    refused(&response);
    let response = harness
        .tool_id(
            "fs_copy_out",
            standalone,
            json!({"from": "/home/cua/x", "to": "x.txt"}),
        )
        .await;
    refused(&response);
}

#[tokio::test]
async fn git_parts_and_swapped_links_are_refused() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness.mock.state.put_file("/home/cua/ok", b"ok".to_vec());
    for target in [
        ".git/hooks/x",
        ".GIT/x",
        "a/.Git/hooks/y",
        "./.git/hooks/a",
        ".g\u{200c}it/hooks/a",
    ] {
        let response = harness
            .tool_id(
                "fs_copy_out",
                id,
                json!({"from": "/home/cua/ok", "to": target}),
            )
            .await;
        refused(&response);
    }
    assert!(!ws.join(".git").exists());
    assert!(!ws.join(".GIT").exists());

    let outside = harness.dir.path().join("outside.txt");
    std::fs::write(&outside, b"SECRET-OUTSIDE").expect("outside");
    let target = ws.join("swap.txt");
    std::fs::write(&target, b"safe").expect("safe");
    let hook_target = target.clone();
    let hook_outside = outside.clone();
    harness
        .server
        .set_host_open_hook(&target.to_string_lossy(), move || {
            let _ = std::fs::remove_file(&hook_target);
            let _ = std::os::unix::fs::symlink(&hook_outside, &hook_target);
        });
    let response = harness
        .tool_id(
            "fs_copy_in",
            id,
            json!({"from": "swap.txt", "to": "/home/cua/swapped"}),
        )
        .await;
    refused(&response);
    assert_eq!(harness.mock.state.file("/home/cua/swapped"), None);
}

#[tokio::test]
async fn copy_guest_paths_are_validated_before_host_work() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "ws");
    let id = harness.create_bound("Desk", &ws).await;
    for args in [
        json!({"from": "inside.txt", "to": "relative"}),
        json!({"from": "inside.txt", "to": "/home/cua/\u{0}x"}),
        json!({"from": "inside.txt"}),
        json!({"to": "/home/cua/x"}),
    ] {
        let response = harness.tool_id("fs_copy_in", id, args).await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }
    for args in [
        json!({"from": "relative", "to": "out.txt"}),
        json!({"from": "/home/cua/\u{0}x", "to": "out.txt"}),
        json!({"from": "/home/cua/x"}),
        json!({"to": "out.txt"}),
    ] {
        let response = harness.tool_id("fs_copy_out", id, args).await;
        assert_json(&response, 400, &error_body("invalid_input", INVALID));
    }
}

#[tokio::test]
async fn copy_out_accepts_dot_relative_and_absolute_workspace_spellings() {
    let harness = super::support::start().await;
    let ws = workspace(&harness, "Ws");
    let id = harness.create_bound("Desk", &ws).await;
    harness
        .mock
        .state
        .put_file("/home/cua/spell.bin", b"spelled".to_vec());
    for (target, expected) in [
        ("./out.txt", ws.join("out.txt")),
        ("./sub/out.txt", ws.join("sub/out.txt")),
    ] {
        let response = harness
            .tool_id(
                "fs_copy_out",
                id,
                json!({"from": "/home/cua/spell.bin", "to": target}),
            )
            .await;
        assert_json(&response, 200, &json!({"result": {"size": 7}}));
        assert_eq!(std::fs::read(&expected).expect("copied"), b"spelled");
    }
    let alias = harness.dir.path().join("alias");
    std::os::unix::fs::symlink(&ws, &alias).expect("alias link");
    let mut absolute = vec![ws.join("resolved.txt"), alias.join("alias.txt")];
    let lower = ws.parent().expect("parent").join("ws");
    if lower != ws && lower.exists() {
        absolute.push(lower.join("case.txt"));
    } else {
        eprintln!("skipping other-case copy out: this volume tells letter cases apart");
    }
    for target in absolute {
        let response = harness
            .tool_id(
                "fs_copy_out",
                id,
                json!({"from": "/home/cua/spell.bin", "to": target.to_string_lossy()}),
            )
            .await;
        assert_json(&response, 200, &json!({"result": {"size": 7}}));
        assert_eq!(
            std::fs::read(&target).expect("copied by absolute path"),
            b"spelled"
        );
    }
}
