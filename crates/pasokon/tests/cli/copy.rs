use std::path::Path;
use std::process::Output;

use serde_json::{Value, json};

use super::harness;
use super::support::{Env, parse_stdout_json, run_raw, stderr_text};

fn copy(env: &Env, cwd: &Path, id: &str, args: &[&str]) -> Output {
    let mut full = vec!["--space", id, "--json"];
    full.extend_from_slice(args);
    run_raw(&env.home, cwd, &[], &full, None)
}

fn succeeded(output: &Output) {
    assert!(output.status.success(), "{}", stderr_text(output));
}

fn failed(output: &Output, expected: &Value, label: &str) {
    assert_eq!(output.status.code(), Some(1), "args: {label}");
    assert_eq!(
        &parse_stdout_json(output),
        expected,
        "args: {label}: {}",
        stderr_text(output)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parent_paths_copy_into_and_out_of_the_workspace_root() {
    let harness = harness::start().await;
    let env = Env::new();
    env.write_harness(&harness);
    let ws = env.cwd.join("ws");
    let src = ws.join("src");
    std::fs::create_dir_all(&src).expect("workspace");
    std::fs::write(ws.join("README.md"), b"read me").expect("README");
    let ws = std::fs::canonicalize(&ws).expect("canonical ws");
    let src = std::fs::canonicalize(&src).expect("canonical src");
    let id = harness.create_bound("Desk", &ws).await.to_string();

    let output = copy(
        &env,
        &src,
        &id,
        &["fs-copy-in", "../README.md", "/home/cua/README.md"],
    );
    succeeded(&output);
    assert_eq!(
        harness.mock.state.file("/home/cua/README.md"),
        Some(b"read me".to_vec())
    );

    let output = copy(
        &env,
        &src,
        &id,
        &["fs-copy-in", "./../README.md", "/home/cua/README2.md"],
    );
    succeeded(&output);
    assert_eq!(
        harness.mock.state.file("/home/cua/README2.md"),
        Some(b"read me".to_vec())
    );

    harness
        .mock
        .state
        .put_file("/home/cua/out.txt", b"out bytes".to_vec());
    let output = copy(
        &env,
        &src,
        &id,
        &["fs-copy-out", "/home/cua/out.txt", "../out.txt"],
    );
    succeeded(&output);
    assert_eq!(parse_stdout_json(&output), json!({"size": 9}));
    assert_eq!(
        std::fs::read(ws.join("out.txt")).expect("out file"),
        b"out bytes"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parent_paths_that_leave_the_workspace_stay_refused() {
    let harness = harness::start().await;
    let env = Env::new();
    env.write_harness(&harness);
    let ws = env.cwd.join("ws");
    let src = ws.join("src");
    std::fs::create_dir_all(&src).expect("workspace");
    std::fs::write(env.cwd.join("outside.md"), b"outside").expect("outside");
    let ws = std::fs::canonicalize(&ws).expect("canonical ws");
    let src = std::fs::canonicalize(&src).expect("canonical src");
    let id = harness.create_bound("Desk", &ws).await.to_string();
    let refused = json!({
        "error": {
            "code": "path_not_allowed",
            "message": "That path is outside the workspace."
        }
    });

    let output = copy(
        &env,
        &src,
        &id,
        &["fs-copy-in", "../../outside.md", "/home/cua/outside.md"],
    );
    failed(&output, &refused, "copy in outside");
    let output = copy(
        &env,
        &src,
        &id,
        &["fs-copy-out", "/home/cua/README.md", "../../out.md"],
    );
    failed(&output, &refused, "copy out outside");
    assert!(!env.cwd.join("out.md").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parent_paths_to_new_folders_and_trailing_parent_dirs() {
    let harness = harness::start().await;
    let env = Env::new();
    env.write_harness(&harness);
    let ws = env.cwd.join("ws");
    let src = ws.join("src");
    std::fs::create_dir_all(&src).expect("workspace");
    let ws = std::fs::canonicalize(&ws).expect("canonical ws");
    let src = std::fs::canonicalize(&src).expect("canonical src");
    let id = harness.create_bound("Desk", &ws).await.to_string();
    harness
        .mock
        .state
        .put_file("/home/cua/out.txt", b"out bytes".to_vec());

    let output = copy(
        &env,
        &src,
        &id,
        &["fs-copy-out", "/home/cua/out.txt", "../missing/out.md"],
    );
    succeeded(&output);
    assert_eq!(
        std::fs::read(ws.join("missing").join("out.md")).expect("out file"),
        b"out bytes"
    );

    let output = copy(
        &env,
        &src,
        &id,
        &["fs-copy-out", "/home/cua/out.txt", "../newdir/"],
    );
    failed(
        &output,
        &json!({
            "error": {
                "code": "invalid_input",
                "message": "The request is not valid."
            }
        }),
        "trailing slash",
    );

    let invalid = json!({
        "error": {
            "code": "invalid_input",
            "message": "The path is not valid."
        }
    });
    for args in [
        vec!["fs-copy-in", "..", "/home/cua/x.md"],
        vec!["fs-copy-out", "/home/cua/out.txt", ".."],
    ] {
        let output = copy(&env, &src, &id, &args);
        failed(&output, &invalid, &format!("{args:?}"));
    }

    let missing = json!({
        "error": {
            "code": "path_not_allowed",
            "message": "That path is outside the workspace."
        }
    });
    let output = copy(
        &env,
        &src,
        &id,
        &["fs-copy-in", "../missing/README.md", "/home/cua/README.md"],
    );
    failed(&output, &missing, "missing copy in source");
}
