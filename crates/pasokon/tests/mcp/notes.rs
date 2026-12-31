use std::time::Duration;

use pasokon_core::{Private, SpaceId};
use serde_json::{Value, json};

use super::harness::{self, Harness};
use super::support::{Env, code, direct};

const MARKER: &str = "SECRET_NOTE_MARKER";
const NOTE_BLOCK: &str = "A person left you a note. Call takeover_status to read it.";

async fn desk() -> (Harness, SpaceId, Env) {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    (harness, id, env)
}

async fn leave_note(harness: &Harness, id: SpaceId) {
    let taken = harness.hub.take(id).await.expect("take");
    harness
        .hub
        .hand_back(id, taken.epoch, Some(Private::new(MARKER)))
        .expect("hand back");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn execute_report_has_note_waiting_and_text_only_comes_from_takeover_status() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    leave_note(&harness, id).await;
    let mut wire = code(&env, Some(&space)).await;

    let response = wire
        .call_tool("execute", json!({"script": "return 'ok';"}))
        .await;
    assert_eq!(response["result"]["isError"], json!(false), "{response}");
    let content = response["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{response}");
    let text = content[0]["text"].as_str().expect("report text");
    assert!(!text.contains(MARKER), "{text}");
    let report: Value = serde_json::from_str(text).expect("report JSON");
    assert_eq!(report["noteWaiting"], json!(true), "{report}");

    let read = wire
        .call_tool(
            "execute",
            json!({"script": "const answer = await pasokon.takeoverStatus({ waitSeconds: 0 }); return answer.notes;"}),
        )
        .await;
    let text = read["result"]["content"][0]["text"].as_str().expect("text");
    let report: Value = serde_json::from_str(text).expect("report JSON");
    assert_eq!(report["ok"], json!(true), "{report}");
    assert_eq!(report["result"], json!([MARKER]), "{report}");
    assert!(report.get("noteWaiting").is_none(), "{report}");
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn direct_answer_adds_the_note_block_and_note_text_only_from_takeover_status() {
    let (harness, id, env) = desk().await;
    let space = id.to_string();
    leave_note(&harness, id).await;
    let mut wire = direct(&env, Some(&space)).await;

    let size = wire.call_tool("get_screen_size", json!({})).await;
    assert_eq!(size["result"]["isError"], json!(false), "{size}");
    let content = size["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 2, "{size}");
    assert_eq!(content[1]["text"], json!(NOTE_BLOCK));
    let whole = serde_json::to_string(&size).expect("response JSON");
    assert!(!whole.contains(MARKER), "{whole}");
    let _: Value =
        serde_json::from_str(content[0]["text"].as_str().expect("size")).expect("size JSON");

    let status = wire
        .call_tool("takeover_status", json!({"waitSeconds": 0}))
        .await;
    assert_eq!(status["result"]["isError"], json!(false), "{status}");
    let content = status["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{status}");
    let value: Value =
        serde_json::from_str(content[0]["text"].as_str().expect("status")).expect("status JSON");
    assert_eq!(value["state"], json!("agent_in_control"), "{value}");
    assert_eq!(value["notes"], json!([MARKER]), "{value}");
    assert!(value.get("noteWaiting").is_none(), "{value}");

    let again = wire.call_tool("get_screen_size", json!({})).await;
    let content = again["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{again}");
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}
