use serde_json::json;

use super::harness;
use super::support::{Env, parse_stdout_json, run_raw, stderr_text};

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

    let output = run_raw(
        &env.home,
        &src,
        &[],
        &[
            "--space",
            &id,
            "--json",
            "fs-copy-in",
            "../README.md",
            "/home/cua/README.md",
        ],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(
        harness.mock.state.file("/home/cua/README.md"),
        Some(b"read me".to_vec())
    );

    let output = run_raw(
        &env.home,
        &src,
        &[],
        &[
            "--space",
            &id,
            "--json",
            "fs-copy-in",
            "./../README.md",
            "/home/cua/README2.md",
        ],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(
        harness.mock.state.file("/home/cua/README2.md"),
        Some(b"read me".to_vec())
    );

    harness
        .mock
        .state
        .put_file("/home/cua/out.txt", b"out bytes".to_vec());
    let output = run_raw(
        &env.home,
        &src,
        &[],
        &[
            "--space",
            &id,
            "--json",
            "fs-copy-out",
            "/home/cua/out.txt",
            "../out.txt",
        ],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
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

    let output = run_raw(
        &env.home,
        &src,
        &[],
        &[
            "--space",
            &id,
            "--json",
            "fs-copy-in",
            "../../outside.md",
            "/home/cua/outside.md",
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        parse_stdout_json(&output),
        refused,
        "{}",
        stderr_text(&output)
    );

    let output = run_raw(
        &env.home,
        &src,
        &[],
        &[
            "--space",
            &id,
            "--json",
            "fs-copy-out",
            "/home/cua/README.md",
            "../../out.md",
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        parse_stdout_json(&output),
        refused,
        "{}",
        stderr_text(&output)
    );
    assert!(!env.cwd.join("out.md").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_folders_and_trailing_parent_dirs_are_invalid_input() {
    let harness = harness::start().await;
    let env = Env::new();
    env.write_harness(&harness);
    let ws = env.cwd.join("ws");
    let src = ws.join("src");
    std::fs::create_dir_all(&src).expect("workspace");
    let ws = std::fs::canonicalize(&ws).expect("canonical ws");
    let src = std::fs::canonicalize(&src).expect("canonical src");
    let id = harness.create_bound("Desk", &ws).await.to_string();
    let invalid = json!({
        "error": {
            "code": "invalid_input",
            "message": "The path is not valid."
        }
    });

    for args in [
        vec!["fs-copy-in", "../missing/README.md", "/home/cua/README.md"],
        vec!["fs-copy-out", "/home/cua/out.txt", "../missing/out.md"],
        vec!["fs-copy-in", "..", "/home/cua/x.md"],
        vec!["fs-copy-out", "/home/cua/out.txt", ".."],
    ] {
        let mut full = vec!["--space", &id, "--json"];
        full.extend(args.iter().copied());
        let output = run_raw(&env.home, &src, &[], &full, None);
        assert_eq!(output.status.code(), Some(1), "args: {args:?}");
        assert_eq!(
            parse_stdout_json(&output),
            invalid,
            "args: {args:?}: {}",
            stderr_text(&output)
        );
    }
}
