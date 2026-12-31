use serde_json::json;

use super::support::calls::script;

#[tokio::test]
async fn exec_bounds_both_streams_and_keeps_edges() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let big_total = 5 * 1024 * 1024 + 3;
    let big = {
        let mut bytes = b"BEGIN".to_vec();
        bytes.resize(5 * 1024 * 1024, b'a');
        bytes.extend_from_slice(b"END");
        bytes
    };
    let big_err = {
        let mut bytes = b"ERRHEAD".to_vec();
        bytes.resize(70 * 1024, b'e');
        bytes.extend_from_slice(b"ERRTAIL");
        bytes
    };
    let omitted_out = big_total - 65_536;
    let omitted_err = (big_err.len() as u64) - 65_536;
    let text_big = String::from_utf8(big.clone()).expect("ascii output");
    harness
        .mock
        .state
        .canned_output
        .lock()
        .expect("canned lock")
        .push(("big-output".to_string(), text_big));
    script(&harness, move |line| match line {
        "big-error" => Some((0, Vec::new(), big_err.clone())),
        _ => None,
    });
    let response = harness
        .tool_id("exec", id, json!({"command": "big-output"}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = &response.json()["result"];
    assert_eq!(result["exitCode"], 0);
    assert_eq!(result["timedOut"], false);
    assert_eq!(result["truncated"], true);
    let stdout = result["stdout"].as_str().expect("stdout");
    assert!(stdout.starts_with("BEGIN"), "{}", &stdout[..40]);
    assert!(stdout.ends_with("END"));
    assert!(stdout.contains(&format!("[... {omitted_out} bytes left out ...]")));
    assert!(stdout.len() < 70_000, "kept bounded: {}", stdout.len());

    let response = harness
        .tool_id("exec", id, json!({"command": "big-error"}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let result = &response.json()["result"];
    assert_eq!(result["truncated"], true);
    let stderr = result["stderr"].as_str().expect("stderr");
    assert!(stderr.starts_with("ERRHEAD"));
    assert!(stderr.ends_with("ERRTAIL"));
    assert!(stderr.contains(&format!("[... {omitted_err} bytes left out ...]")));
    assert!(stderr.len() < 70_000);
}

#[tokio::test]
async fn exec_never_cuts_a_character_at_our_border() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let head_case = {
        let mut bytes = vec![b'a'; 32_767];
        bytes.extend_from_slice("é".as_bytes());
        let rest = 71_680 - bytes.len();
        bytes.extend(vec![b'b'; rest]);
        bytes
    };
    let tail_case = {
        let mut bytes = vec![b'a'; 32_768];
        bytes.extend(vec![b'c'; 4]);
        bytes.extend_from_slice("é".as_bytes());
        let rest = 65_541 - bytes.len();
        bytes.extend(vec![b'd'; rest]);
        bytes
    };
    script(&harness, move |line| match line {
        "head-border" => Some((0, head_case.clone(), Vec::new())),
        "tail-border" => Some((0, tail_case.clone(), Vec::new())),
        _ => None,
    });
    let response = harness
        .tool_id("exec", id, json!({"command": "head-border"}))
        .await;
    let result = &response.json()["result"];
    let stdout = result["stdout"].as_str().expect("stdout");
    assert_eq!(result["truncated"], true);
    assert!(!stdout.contains('\u{fffd}'), "{stdout}");
    assert!(stdout.starts_with(&"a".repeat(32_767)));
    assert!(stdout.contains("\n[... 6145 bytes left out ...]\n"));
    assert!(stdout.ends_with(&"b".repeat(32_768)));

    let response = harness
        .tool_id("exec", id, json!({"command": "tail-border"}))
        .await;
    let result = &response.json()["result"];
    let stdout = result["stdout"].as_str().expect("stdout");
    assert_eq!(result["truncated"], true);
    assert!(!stdout.contains('\u{fffd}'), "{stdout}");
    assert!(stdout.contains("\n[... 6 bytes left out ...]\n"));
    assert!(stdout.ends_with(&"d".repeat(32_767)));
}
