use base64::Engine as _;
use serde_json::json;

use super::prepared::{Prepared, Reply, ok_result, request_json};
use super::support::{Env, parse_stdout_json, stderr_text};

const TOO_LARGE: &str = "The input is too large.";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn text_keeps_umlauts_emoji_a_last_newline_and_leading_dashes() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({})))).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");

    let text = "héllo 🌍\n";
    let output = env.run(&["type-text", "-", "--json"], &[], Some(text.as_bytes()));
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(request_json(&request)["args"], json!({"text": text}));

    let output = env.run(&["type-text", "-starts-with-dash", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"],
        json!({"text": "-starts-with-dash"})
    );

    let output = env.run(&["exec", "--json", "-command"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"],
        json!({"command": "-command"})
    );

    let output = env.run(
        &["request-human-takeover", "-reason", "--once", "--json"],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(request_json(&request)["args"], json!({"reason": "-reason"}));

    let output = env.run(&["--json", "type-text", "--", "-h"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(request_json(&request)["args"], json!({"text": "-h"}));

    let output = env.run(&["--json", "press-key", "--", "-h"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(request_json(&request)["args"], json!({"key": "-h"}));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stdin_at_the_limit_is_sent_and_one_byte_more_is_refused() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({})))).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let text_limit = 256 * 1024;
    let write_limit = 1024 * 1024;
    let at_text = vec![b'a'; text_limit];
    let at_write = vec![b'a'; write_limit];
    let over_text = vec![b'a'; text_limit + 1];
    let over_write = vec![b'a'; write_limit + 1];

    let output = env.run(&["type-text", "-", "--json"], &[], Some(&at_text));
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"]["text"]
            .as_str()
            .expect("text")
            .len(),
        text_limit
    );

    let output = env.run(
        &["fs-write", "/home/cua/max", "--json"],
        &[],
        Some(&at_write),
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    let args = &request_json(&request)["args"];
    assert_eq!(
        args["content"].as_str().expect("content").len(),
        write_limit
    );
    assert!(args.get("encoding").is_none());
    assert_eq!(server.count(), 2, "both exact-limit inputs were sent");

    let cases: Vec<(Vec<&str>, &[u8])> = vec![
        (vec!["type-text", "-", "--json"], &over_text),
        (vec!["exec", "-", "--json"], &over_text),
        (
            vec!["request-human-takeover", "-", "--once", "--json"],
            &over_text,
        ),
        (vec!["fs-write", "/home/cua/big", "--json"], &over_write),
    ];
    for (args, input) in cases {
        let output = env.run(&args, &[], Some(input));
        assert_eq!(output.status.code(), Some(1), "args: {args:?}");
        assert_eq!(
            parse_stdout_json(&output),
            super::support::error_envelope("file_too_large", TOO_LARGE),
            "args: {args:?}"
        );
        assert!(output.stderr.is_empty(), "args: {args:?}");
    }
    assert_eq!(server.count(), 2, "nothing may be sent over the limit");

    let output = env.run(&["type-text", "-", "--json"], &[], Some(b"\xff\xfe"));
    assert_eq!(output.status.code(), Some(1));
    let error = parse_stdout_json(&output);
    assert_eq!(error["error"]["code"], "invalid_input");
    assert!(output.stderr.is_empty());
    assert_eq!(server.count(), 2, "bad UTF-8 is refused locally");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fs_write_sends_utf8_as_text_and_binary_as_base64() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_result(&json!({"size": 5})))).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");

    let raw = vec![0u8, 0xff, 0xfe, 0x80, b'\n'];
    let output = env.run(
        &["fs-write", "/home/cua/bin.dat", "--json"],
        &[],
        Some(&raw),
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"],
        json!({
            "path": "/home/cua/bin.dat",
            "content": base64::engine::general_purpose::STANDARD.encode(&raw),
            "encoding": "base64"
        })
    );

    let text = "héllo\n";
    let output = env.run(
        &["fs-write", "/home/cua/text.txt", "--json"],
        &[],
        Some(text.as_bytes()),
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"],
        json!({"path": "/home/cua/text.txt", "content": text})
    );

    let output = env.run(
        &[
            "fs-write",
            "/home/cua/flag.txt",
            "--content",
            "from-flag",
            "--json",
        ],
        &[],
        Some(b"ignored"),
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let request = server.requests().pop().expect("request");
    assert_eq!(
        request_json(&request)["args"],
        json!({"path": "/home/cua/flag.txt", "content": "from-flag"})
    );
}
