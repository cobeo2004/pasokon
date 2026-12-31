use std::time::Duration;

use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::harness::{self, Harness};
use super::support::{Env, code};

const ARGUMENTS_MESSAGE: &str = "The arguments are script and timeoutSeconds.";
const NO_COMPUTER: &str =
    "This workspace has no computer. A person can make one in the Pasokon panel in Orca.";

async fn desk() -> (Harness, SpaceId, Env) {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    (harness, id, env)
}

fn report(response: &Value) -> Value {
    let content = response["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{response}");
    serde_json::from_str(content[0]["text"].as_str().expect("text")).expect("report JSON")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn result_and_script_error_keep_the_report_and_line() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;

    let ok = wire
        .call_tool("execute", json!({"script": "return 40 + 2;"}))
        .await;
    assert_eq!(ok["result"]["isError"], json!(false), "{ok}");
    assert!(ok["result"].get("structuredContent").is_none(), "{ok}");
    let value = report(&ok);
    assert_eq!(
        value,
        json!({"ok": true, "result": 42, "logs": [], "callsMade": 0, "images": []})
    );

    let error = wire
        .call_tool(
            "execute",
            json!({"script": "const a = 1;\nthrow new Error('boom');"}),
        )
        .await;
    assert_eq!(error["result"]["isError"], json!(true), "{error}");
    let value = report(&error);
    assert_eq!(value["ok"], json!(false));
    assert_eq!(value["error"]["code"], json!("script_error"));
    assert_eq!(value["error"]["message"], json!("Error: boom"));
    assert_eq!(value["error"]["line"], json!(2));
    assert_eq!(value["logs"], json!([]));
    assert_eq!(value["callsMade"], json!(0));
    assert_eq!(value["images"], json!([]));

    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn attached_and_returned_pictures_are_image_blocks_without_base64_text() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let script = "await pasokon.attachImage({ image: '/9j/', mimeType: 'image/jpeg', width: 2, height: 3 });\nreturn { image: '/9j/', mimeType: 'image/jpeg', width: 4, height: 5 };";
    let response = wire.call_tool("execute", json!({"script": script})).await;
    assert_eq!(response["result"]["isError"], json!(false), "{response}");
    let content = response["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 3, "{response}");
    let text = content[0]["text"].as_str().expect("report text");
    assert!(!text.contains("/9j/"), "{text}");
    assert!(!text.contains("L9j/"), "{text}");
    let value: Value = serde_json::from_str(text).expect("report JSON");
    assert_eq!(value["ok"], json!(true));
    assert_eq!(value["result"], json!({"attachedImage": 2}));
    assert_eq!(
        value["images"],
        json!([
            {"width": 2, "height": 3, "mimeType": "image/jpeg"},
            {"width": 4, "height": 5, "mimeType": "image/jpeg"}
        ])
    );
    for block in &content[1..] {
        assert_eq!(block["type"], json!("image"));
        assert_eq!(block["data"], json!("/9j/"));
        assert_eq!(block["mimeType"], json!("image/jpeg"));
    }
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_arguments_are_a_fixed_invalid_input_report() {
    let env = Env::new();
    let mut wire = code(&env, None).await;
    let big = "a".repeat(64 * 1024 + 1);
    let cases = [
        json!({}),
        json!({"script": 5}),
        json!({"script": "return 1;", "timeoutSeconds": 0}),
        json!({"script": "return 1;", "timeoutSeconds": 301}),
        json!({"script": "return 1;", "extra": "SECRET_EXTRA"}),
        json!({"script": big}),
        json!({"script": ""}),
    ];
    for arguments in cases {
        let response = wire.call_tool("execute", arguments).await;
        assert_eq!(response["result"]["isError"], json!(true), "{response}");
        let content = response["result"]["content"].as_array().expect("content");
        assert_eq!(content.len(), 1, "{response}");
        let text = content[0]["text"].as_str().expect("text");
        assert!(!text.contains("SECRET_EXTRA"), "{text}");
        let value: Value = serde_json::from_str(text).expect("report JSON");
        assert_eq!(value["ok"], json!(false), "{value}");
        assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
        assert_eq!(
            value["error"]["message"],
            json!(ARGUMENTS_MESSAGE),
            "{value}"
        );
        assert_eq!(value["logs"], json!([]));
        assert_eq!(value["callsMade"], json!(0));
        assert_eq!(value["images"], json!([]));
    }
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn report_text_equals_pasokon_run_json() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let script = "console.log('hello');\nawait pasokon.attachImage({ image: '/9j/', mimeType: 'image/jpeg', width: 3, height: 4 });\nreturn { sum: 2 + 3 };";
    let response = wire
        .call_tool("execute", json!({"script": script, "timeoutSeconds": 30}))
        .await;
    assert_eq!(response["result"]["isError"], json!(false), "{response}");
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("report text");
    let output = env.run(
        &[
            "--space",
            &space,
            "run",
            "-e",
            script,
            "--timeout",
            "30",
            "--json",
        ],
        &[],
        None,
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout UTF-8");
    assert_eq!(text, stdout.trim_end());
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn execute_without_a_computer_reports_space_not_found() {
    let harness = harness::start().await;
    let env = Env::new();
    env.write_harness(&harness);
    let mut wire = code(&env, None).await;
    let response = wire
        .call_tool("execute", json!({"script": "return 1 + 1"}))
        .await;
    assert_eq!(response["result"]["isError"], json!(true), "{response}");
    let value = report(&response);
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("space_not_found"), "{value}");
    assert_eq!(value["error"]["message"], json!(NO_COMPUTER), "{value}");
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}
