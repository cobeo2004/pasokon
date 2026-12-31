use serde_json::{Value, json};

use super::prepared::{Prepared, Reply, ok_result, request_json};
use super::support::{Env, parse_stdout_json, stderr_text, stdout_text};

const TAB: &str = "0123456789ABCDEF0123456789ABCDEF";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn browser_click_usage_errors_send_nothing_and_exit_two() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({})))).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let cases: Vec<Vec<&str>> = vec![
        vec!["browser-click"],
        vec!["browser-click", "1"],
        vec!["browser-click", "1", "2", "--selector", "#x"],
        vec!["browser-click", "--selector", "#x", "1", "2"],
        vec!["--json", "browser-click", "--selector", "#x", "1"],
    ];
    for args in cases {
        let output = env.run(&args, &[], None);
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        let stderr = stderr_text(&output);
        assert!(
            stderr.contains("error: browser-click needs --selector or x and y"),
            "args: {args:?}: {stderr}"
        );
    }
    assert_eq!(server.count(), 0, "usage errors must send nothing");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn browser_options_left_out_stay_out_of_the_json() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"value": "ok"})))).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let cases: Vec<(Vec<&str>, Value)> = vec![
        (
            vec!["browser-open", "about:blank"],
            json!({"url": "about:blank"}),
        ),
        (vec!["browser-state"], json!({})),
        (vec!["browser-click", "1", "2"], json!({"x": 1.0, "y": 2.0})),
        (
            vec!["browser-click", "--selector", "#go"],
            json!({"selector": "#go"}),
        ),
        (vec!["browser-type", "hi"], json!({"text": "hi"})),
        (vec!["browser-eval", "1"], json!({"script": "1"})),
    ];
    for (mut args, expected) in cases {
        args.push("--json");
        let output = env.run(&args, &[], None);
        assert!(
            output.status.success(),
            "args: {args:?}: {}",
            stderr_text(&output)
        );
        let request = server.requests().pop().expect("request");
        assert_eq!(request_json(&request)["args"], expected, "args: {args:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn browser_click_keeps_negative_fractional_coordinates_and_options() {
    let server =
        Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"x": -1.5, "y": 2.25})))).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let output = env.run(
        &[
            "browser-click",
            "-10.5",
            "20.25",
            "--tab",
            TAB,
            "--button",
            "middle",
            "--count",
            "3",
            "--json",
        ],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"],
        json!({
            "x": -10.5,
            "y": 20.25,
            "tabId": TAB,
            "button": "middle",
            "count": 3
        })
    );
    assert_eq!(parse_stdout_json(&output), json!({"x": -1.5, "y": 2.25}));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn browser_input_reads_stdin_and_leading_dashes() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"value": "ok"})))).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");

    let output = env.run(&["browser-type", "-", "--json"], &[], Some(b"from stdin\n"));
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"],
        json!({"text": "from stdin\n"})
    );

    let output = env.run(&["browser-type", "-dash", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(request_json(&request)["args"], json!({"text": "-dash"}));

    let output = env.run(&["--json", "browser-type", "--", "-h"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(request_json(&request)["args"], json!({"text": "-h"}));

    let output = env.run(&["browser-eval", "-", "--json"], &[], Some(b"return 1\n"));
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"],
        json!({"script": "return 1\n"})
    );

    let output = env.run(&["browser-eval", "-dash", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(request_json(&request)["args"], json!({"script": "-dash"}));

    let output = env.run(&["--json", "browser-eval", "--", "-h"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(request_json(&request)["args"], json!({"script": "-h"}));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn browser_eval_prints_a_thrown_script_and_exits_one() {
    let server = Prepared::start(|index, _| {
        let result = if index < 2 {
            json!({"error": "Error: boom"})
        } else {
            json!({"value": 42})
        };
        Reply::Bytes(ok_result(&result))
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");

    let output = env.run(&["browser-eval", "boom"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(
        serde_json::from_str::<Value>(&stdout_text(&output)).expect("JSON output"),
        json!({"error": "Error: boom"})
    );

    let output = env.run(&["browser-eval", "boom", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(stdout_text(&output).matches('\n').count(), 1);
    assert_eq!(parse_stdout_json(&output), json!({"error": "Error: boom"}));

    let output = env.run(&["browser-eval", "1 + 1"], &[], None);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        serde_json::from_str::<Value>(&stdout_text(&output)).expect("JSON output"),
        json!({"value": 42})
    );

    let output = env.run(&["browser-eval", "1 + 1", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(parse_stdout_json(&output), json!({"value": 42}));
}
