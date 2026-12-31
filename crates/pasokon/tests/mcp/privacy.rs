use std::time::Duration;

use pasokon_core::{Private, SpaceId};
use serde_json::{Value, json};

use super::harness::{self, Harness};
use super::support::{Env, direct, with_args};

const SCRIPT_MARKER: &str = "SECRET_SCRIPT_MARKER";
const SEARCH_MARKER: &str = "SECRET_SEARCH_ARG_MARKER";
const ARG_MARKER: &str = "SECRET_ARG_MARKER";
const LOG_MARKER: &str = "SECRET_LOG_MARKER";
const NOTE_MARKER: &str = "SECRET_NOTE_MARKER";

async fn desk() -> (Harness, SpaceId, Env) {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    (harness, id, env)
}

fn assert_clean_stderr(stderr: &str, extra: &[&str]) {
    assert!(stderr.is_empty(), "stderr was not empty: {stderr}");
    for marker in [
        SCRIPT_MARKER,
        SEARCH_MARKER,
        ARG_MARKER,
        LOG_MARKER,
        NOTE_MARKER,
    ]
    .into_iter()
    .chain(extra.iter().copied())
    {
        assert!(!stderr.contains(marker), "{marker} in stderr: {stderr}");
    }
}

fn assert_json_rpc_lines(lines: &[String]) {
    assert!(!lines.is_empty(), "no stdout lines");
    for line in lines {
        let value: Value = serde_json::from_str(line).expect("stdout line is JSON");
        assert_eq!(value["jsonrpc"], json!("2.0"), "{line}");
        assert!(
            value.get("id").is_some() || value.get("method").is_some(),
            "{line}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn markers_never_reach_stderr_even_with_rust_log_trace() {
    let (harness, id, env) = desk().await;
    let taken = harness.hub.take(id).await.expect("take");
    harness
        .hub
        .hand_back(id, taken.epoch, Some(Private::new(NOTE_MARKER)))
        .expect("hand back");
    let space = id.to_string();
    let mut wire = with_args(&env, &["--space", &space, "mcp"], &[("RUST_LOG", "trace")]).await;
    let search = wire
        .call_tool("search", json!({"query": SEARCH_MARKER}))
        .await;
    assert_eq!(search["result"]["isError"], json!(false), "{search}");
    let script = format!(
        "const scriptMarker = '{SCRIPT_MARKER}';\nconsole.log('{LOG_MARKER}');\nawait pasokon.typeText({{ text: '{ARG_MARKER}' }});\nconst notes = await pasokon.takeoverStatus({{ waitSeconds: 0 }});\nreturn {{ scriptMarker, notes: notes.notes }};"
    );
    let response = wire.call_tool("execute", json!({"script": script})).await;
    assert_eq!(response["result"]["isError"], json!(false), "{response}");
    let report_text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("report text");
    let report: Value = serde_json::from_str(report_text).expect("report JSON");
    assert_eq!(report["ok"], json!(true), "{report}");
    assert_eq!(report["logs"], json!([LOG_MARKER]), "{report}");
    assert_eq!(report["result"]["scriptMarker"], json!(SCRIPT_MARKER));
    assert_eq!(report["result"]["notes"], json!([NOTE_MARKER]));
    wire.close_stdin().await;
    let status = wire.wait_exit(Duration::from_secs(5)).await.expect("exit");
    assert_eq!(status.code(), Some(0));
    wire.finish_stdout();
    let stderr = wire.finish_stderr();
    assert_clean_stderr(
        &stderr,
        &[
            harness.server.agent_token(),
            &harness.port().to_string(),
            &space,
        ],
    );
    assert_json_rpc_lines(&wire.raw_lines());

    let direct_id = harness.create_space("Direct").await;
    let direct_space = direct_id.to_string();
    let mut direct_wire = direct(&env, Some(&direct_space)).await;
    let direct_response = direct_wire
        .call_tool("type_text", json!({"text": ARG_MARKER}))
        .await;
    assert_eq!(
        direct_response["result"]["isError"],
        json!(false),
        "{direct_response}"
    );
    direct_wire.close_stdin().await;
    let status = direct_wire
        .wait_exit(Duration::from_secs(5))
        .await
        .expect("exit");
    assert_eq!(status.code(), Some(0));
    direct_wire.finish_stdout();
    let stderr = direct_wire.finish_stderr();
    assert_clean_stderr(
        &stderr,
        &[
            harness.server.agent_token(),
            &harness.port().to_string(),
            &direct_space,
        ],
    );
    assert_json_rpc_lines(&direct_wire.raw_lines());
}
