use serde_json::{Value, json};

use super::prepared::{Prepared, Reply, error_response, response};
use super::support::{Env, parse_stdout_json, stderr_text, stdout_text};

const NOTE_LINE: &str = "pasokon: a person handed control back with a note. Run \"pasokon takeover-status\" to read it.\n";
const WAIT_LINE: &str = "Run \"pasokon takeover-status\" to wait until they hand back.\n";

fn noted(result: Value) -> Vec<u8> {
    response(
        200,
        json!({"result": result, "noteWaiting": true})
            .to_string()
            .as_bytes(),
    )
}

fn exec_result(exit_code: Option<i32>, stdout: &str, stderr: &str) -> Value {
    json!({
        "exitCode": exit_code,
        "signal": null,
        "timedOut": false,
        "stdout": stdout,
        "stderr": stderr,
        "truncated": false,
        "droppedBytes": 0
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_note_prints_one_stderr_line_and_keeps_stdout() {
    let server = Prepared::start(|index, _| match index {
        0 => Reply::Bytes(noted(json!({"a": 1}))),
        1 => Reply::Bytes(noted(json!({"a": 1}))),
        2 => Reply::Bytes(noted(exec_result(Some(3), "partial", "err\n"))),
        3 => Reply::Bytes(noted(json!({
            "content": "raw\nbytes",
            "encoding": "utf8",
            "size": 9
        }))),
        _ => Reply::Bytes(error_response(
            400,
            "invalid_input",
            "The request is not valid.",
        )),
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");

    let output = env.run(&["get-screen-size"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(parse_stdout_json(&output), json!({"a": 1}));
    assert_eq!(stderr_text(&output), NOTE_LINE);

    let output = env.run(&["get-screen-size", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let stdout = stdout_text(&output);
    assert_eq!(stdout, "{\"a\":1}\n");
    assert_eq!(stdout.matches('\n').count(), 1, "{stdout:?}");
    assert_eq!(parse_stdout_json(&output), json!({"a": 1}));
    assert_eq!(stderr_text(&output), NOTE_LINE);

    let output = env.run(&["exec", "echo"], &[], None);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout, b"partial");
    assert_eq!(stderr_text(&output), format!("err\n{NOTE_LINE}"));

    let output = env.run(&["fs-read", "/home/cua/x"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(output.stdout, b"raw\nbytes");
    assert_eq!(stderr_text(&output), NOTE_LINE);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn human_in_control_adds_a_second_text_error_line_only_without_json() {
    let server = Prepared::start(|_, _| {
        Reply::Bytes(error_response(
            409,
            "human_in_control",
            "Human is in control.",
        ))
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");

    let output = env.run(&["space-list"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr_text(&output),
        format!("pasokon: Human is in control. (human_in_control)\n{WAIT_LINE}")
    );

    let output = env.run(&["space-list", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let stdout = stdout_text(&output);
    assert_eq!(stdout.matches('\n').count(), 1, "{stdout:?}");
    assert_eq!(
        parse_stdout_json(&output),
        json!({
            "error": {
                "code": "human_in_control",
                "message": "Human is in control."
            }
        })
    );
}
