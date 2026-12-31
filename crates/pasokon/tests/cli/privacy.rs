use serde_json::json;

use super::harness;
use super::prepared::{Prepared, Reply, error_response, request_json};
use super::support::{Env, parse_stdout_json, stderr_text, stdout_text};

const SECRETS: [&str; 7] = [
    "SECRET_TEXT_PRIVACY",
    "SECRET_STDIN_PRIVACY",
    "SECRET_COMMAND_PRIVACY",
    "SECRET_CONTENT_PRIVACY",
    "SECRET_REASON_PRIVACY",
    "SECRET_BROWSER_TEXT_PRIVACY",
    "SECRET_BROWSER_SCRIPT_PRIVACY",
];

fn assert_clean(output: &std::process::Output) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    for secret in SECRETS {
        assert!(!stderr.contains(secret), "secret in stderr: {stderr}");
        assert!(!stdout.contains(secret), "secret in stdout: {stdout}");
    }
    for token in ["secret-file-token", "secret-env-token"] {
        assert!(!stderr.contains(token), "token in stderr: {stderr}");
        assert!(!stdout.contains(token), "token in stdout: {stdout}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn secrets_and_tokens_never_appear_when_the_daemon_refuses() {
    let server = Prepared::start(|_, _| {
        Reply::Bytes(error_response(
            400,
            "invalid_input",
            "The request is not valid.",
        ))
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "secret-file-token");
    let cases: Vec<(Vec<&str>, Option<&[u8]>)> = vec![
        (vec!["type-text", "SECRET_TEXT_PRIVACY"], None),
        (vec!["type-text", "-"], Some(b"SECRET_STDIN_PRIVACY\n")),
        (vec!["exec", "SECRET_COMMAND_PRIVACY"], None),
        (
            vec![
                "fs-write",
                "/home/cua/x",
                "--content",
                "SECRET_CONTENT_PRIVACY",
            ],
            None,
        ),
        (
            vec!["request-human-takeover", "SECRET_REASON_PRIVACY", "--once"],
            None,
        ),
        (vec!["browser-type", "SECRET_BROWSER_TEXT_PRIVACY"], None),
        (
            vec!["browser-type", "-"],
            Some(b"SECRET_BROWSER_TEXT_PRIVACY\n"),
        ),
        (vec!["browser-eval", "SECRET_BROWSER_SCRIPT_PRIVACY"], None),
        (
            vec!["browser-eval", "-"],
            Some(b"SECRET_BROWSER_SCRIPT_PRIVACY\n"),
        ),
    ];
    for (args, stdin) in cases {
        let output = env.run(&args, &[], stdin);
        assert_eq!(output.status.code(), Some(1), "args: {args:?}");
        assert_clean(&output);
        let expected = if args[0] == "request-human-takeover" {
            "Waiting for a person.\npasokon: The request is not valid. (invalid_input)\n"
        } else {
            "pasokon: The request is not valid. (invalid_input)\n"
        };
        assert_eq!(stderr_text(&output), expected);
        assert!(server.count() > 0);
    }

    let output = env.run(&["type-text", "SECRET_TEXT_PRIVACY", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert_clean(&output);
    assert!(output.stderr.is_empty());
    assert_eq!(
        parse_stdout_json(&output),
        json!({"error": {"code": "invalid_input", "message": "The request is not valid."}})
    );
    assert_eq!(
        request_json(&server.requests().pop().expect("request"))["args"]["text"],
        "SECRET_TEXT_PRIVACY"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tokens_never_appear_in_a_double_401_refusal() {
    let server =
        Prepared::start(|_, _| Reply::Bytes(error_response(401, "unauthorized", "Unauthorized.")))
            .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "secret-file-token");
    let output = env.run(
        &["space-list"],
        &[("PASOKON_TOKEN", "secret-env-token")],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_clean(&output);
    assert_eq!(
        stderr_text(&output),
        "pasokon: The service refused this command. Try again. (backend_failed)\n"
    );
    assert_eq!(server.count(), 2);
    let output = env.run(
        &["space-list", "--json"],
        &[("PASOKON_TOKEN", "secret-env-token")],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_clean(&output);
    assert_eq!(
        parse_stdout_json(&output),
        json!({
            "error": {
                "code": "backend_failed",
                "message": "The service refused this command. Try again."
            }
        })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_real_daemon_refusal_does_not_echo_the_secret() {
    let harness = harness::start().await;
    let env = Env::new();
    env.write_harness(&harness);
    let output = env.run(
        &[
            "type-text",
            "SECRET_TEXT_PRIVACY",
            "--space",
            "0123456789abcdef",
        ],
        &[],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_clean(&output);
    assert_eq!(
        stderr_text(&output),
        "pasokon: Space not found. (space_not_found)\n"
    );
    assert!(stdout_text(&output).is_empty());
}
