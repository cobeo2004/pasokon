use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use super::prepared::{Prepared, Reply, error_response, ok_result};
use super::support::{Env, parse_stdout_json, stderr_text, stdout_text};

fn exec_result(
    exit_code: Option<i32>,
    signal: Option<&str>,
    timed_out: bool,
    stdout: &str,
    stderr: &str,
    dropped: u64,
) -> Value {
    json!({
        "exitCode": exit_code,
        "signal": signal,
        "timedOut": timed_out,
        "stdout": stdout,
        "stderr": stderr,
        "truncated": dropped > 0,
        "droppedBytes": dropped
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn json_is_one_line_for_results_and_errors_and_human_output_is_readable() {
    let server = Prepared::start(|index, _| match index {
        0 => Reply::Bytes(ok_result(&json!({
            "message": "line1\nline2",
            "list": [1, 2]
        }))),
        1 => Reply::Bytes(error_response(
            400,
            "invalid_input",
            "The request is not valid.",
        )),
        2 => Reply::Bytes(ok_result(&json!({}))),
        3 => Reply::Bytes(ok_result(&json!({"a": 1}))),
        _ => Reply::Bytes(error_response(
            409,
            "space_busy",
            "Another agent is working with this Space.",
        )),
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");

    let output = env.run(&["space-list", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert!(output.stderr.is_empty());
    let stdout = stdout_text(&output);
    assert_eq!(stdout.matches('\n').count(), 1, "{stdout:?}");
    assert_eq!(
        parse_stdout_json(&output),
        json!({"message": "line1\nline2", "list": [1, 2]})
    );

    let output = env.run(&["click", "1", "2", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let stdout = stdout_text(&output);
    assert_eq!(stdout.matches('\n').count(), 1, "{stdout:?}");
    assert_eq!(
        parse_stdout_json(&output),
        json!({"error": {"code": "invalid_input", "message": "The request is not valid."}})
    );

    let output = env.run(&["space-list"], &[], None);
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());

    let output = env.run(&["space-list"], &[], None);
    assert!(output.status.success());
    let stdout = stdout_text(&output);
    assert!(stdout.contains('\n'), "{stdout:?}");
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).expect("pretty JSON"),
        json!({"a": 1})
    );

    let output = env.run(&["space-list"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr_text(&output),
        "pasokon: Another agent is working with this Space. (space_busy)\n"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exec_exit_codes_streams_notices_and_json_mode() {
    let server = Prepared::start(|index, _| match index {
        0 => Reply::Bytes(ok_result(&exec_result(
            Some(0),
            None,
            false,
            "out\n",
            "err\n",
            0,
        ))),
        1 => Reply::Bytes(ok_result(&exec_result(
            Some(3),
            None,
            false,
            "partial",
            "",
            0,
        ))),
        2 => Reply::Bytes(ok_result(&exec_result(
            None,
            Some("TERM"),
            false,
            "",
            "",
            0,
        ))),
        3 => Reply::Bytes(ok_result(&exec_result(None, None, true, "", "", 0))),
        4 => Reply::Bytes(ok_result(&exec_result(Some(0), None, false, "a", "", 7))),
        5 => Reply::Bytes(ok_result(&exec_result(
            None,
            Some("USR1"),
            false,
            "",
            "",
            0,
        ))),
        6 => Reply::Bytes(ok_result(&json!({
            "exitCode": 0,
            "signal": null,
            "timedOut": false,
            "stdout": "a",
            "stderr": "",
            "truncated": true,
            "droppedBytes": 0
        }))),
        7 => Reply::Bytes(ok_result(&exec_result(
            Some(3),
            None,
            false,
            "json-out",
            "json-err",
            0,
        ))),
        8 => Reply::Bytes(ok_result(&exec_result(
            None,
            Some("KILL"),
            false,
            "",
            "",
            0,
        ))),
        _ => Reply::Bytes(error_response(
            400,
            "invalid_input",
            "The request is not valid.",
        )),
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"out\n");
    assert_eq!(output.stderr, b"err\n");

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout, b"partial");
    assert!(output.stderr.is_empty());

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(143));

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(124));
    assert_eq!(
        stderr_text(&output),
        "pasokon: the command ran out of time.\n"
    );

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"a");
    assert_eq!(
        stderr_text(&output),
        "pasokon: 7 bytes of output were left out.\n"
    );

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(138), "SIGUSR1 is 10 on Linux");
    assert!(output.stderr.is_empty());

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"a");
    assert_eq!(
        stderr_text(&output),
        "pasokon: some of the output was left out.\n"
    );

    let output = env.run(&["exec", "echo", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        parse_stdout_json(&output),
        exec_result(Some(3), None, false, "json-out", "json-err", 0)
    );
    assert_eq!(stdout_text(&output).matches('\n').count(), 1);

    let output = env.run(&["exec", "echo", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        parse_stdout_json(&output),
        exec_result(None, Some("KILL"), false, "", "", 0)
    );

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr_text(&output),
        "pasokon: The request is not valid. (invalid_input)\n"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closed_stdout_ends_quietly_with_one() {
    let body = json!({"data": "x".repeat(200_000)}).to_string();
    let bytes = ok_result(&serde_json::from_str(&body).expect("value"));
    let server =
        Prepared::start(move |_, _| Reply::Slow(Duration::from_millis(100), bytes.clone())).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let mut child = Command::new(env!("CARGO_BIN_EXE_pasokon"))
        .env_clear()
        .env("HOME", &env.home)
        .current_dir(&env.cwd)
        .args(["space-list"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pasokon");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait pasokon");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty(), "{}", stderr_text(&output));
    assert!(output.stdout.is_empty());
}
