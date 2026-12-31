use std::time::Duration;

use pasokon_core::Owner;
use serde_json::json;

use super::super::harness;
use super::super::prepared::{request_json, request_line};
use super::super::proxy::RecordingProxy;
use super::super::support::{Env, parse_stdout_json, stderr_text};
use super::super::wait::wait_until;
use super::support::{owner_is, wait_output};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_once_stops_after_the_first_answer() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = RecordingProxy::start(harness.port()).await;
    let env = Env::new();
    env.write_info(proxy.port, std::process::id(), harness.server.agent_token());
    let space = id.to_string();
    let child = env.spawn(
        &[
            "request-human-takeover",
            "--once",
            "--timeout-seconds",
            "30",
            "need a person",
            "--space",
            &space,
            "--json",
        ],
        &[],
    );
    wait_until(
        || async {
            owner_is(&harness, id, Owner::AgentRequestedHuman)
                .await
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "{}", take.text());
    let output = wait_output(child).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr_text(&output));
    assert_eq!(
        parse_stdout_json(&output),
        json!({
            "state": "human_in_control",
            "next": "A person is in control. Call takeover_status again to wait until they hand back.",
            "epoch": 3
        })
    );
    assert_eq!(stderr_text(&output), "Waiting for a person.\n");
    let requests = proxy.requests();
    assert_eq!(requests.len(), 1, "--once must not ask for status");
    assert_eq!(
        request_line(&requests[0]),
        "POST /v1/agent/tools/request_human_takeover HTTP/1.1"
    );
    assert_eq!(
        request_json(&requests[0])["args"],
        json!({"reason": "need a person", "timeoutSeconds": 30})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_waits_for_the_note_and_sends_the_request_once() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = RecordingProxy::start(harness.port()).await;
    let env = Env::new();
    env.write_info(proxy.port, std::process::id(), harness.server.agent_token());
    let space = id.to_string();
    let child = env.spawn(
        &[
            "request-human-takeover",
            "need help",
            "--space",
            &space,
            "--json",
        ],
        &[],
    );
    wait_until(
        || async {
            owner_is(&harness, id, Owner::AgentRequestedHuman)
                .await
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "{}", take.text());
    wait_until(
        || async { (proxy.count() >= 2).then_some(()) },
        Duration::from_secs(5),
    )
    .await;
    let epoch = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space")
        .lease
        .epoch;
    let hand_back = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            &json!({"epoch": epoch, "note": "note for agent"}).to_string(),
        )
        .await;
    assert_eq!(hand_back.status, 200, "{}", hand_back.text());
    let output = wait_output(child).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr_text(&output));
    let value = parse_stdout_json(&output);
    assert_eq!(value["state"], "agent_in_control");
    assert_eq!(value["epoch"], 4);
    assert_eq!(value["notes"], json!(["note for agent"]));
    assert_eq!(stderr_text(&output), "Waiting for a person.\n");
    let requests = proxy.requests();
    let request_count = requests
        .iter()
        .filter(|request| request_line(request).contains("/request_human_takeover "))
        .count();
    assert_eq!(request_count, 1, "the request must be sent once");
    assert!(
        requests
            .iter()
            .any(|request| request_line(request).contains("/takeover_status "))
    );
    let status = requests
        .iter()
        .find(|request| request_line(request).contains("/takeover_status "))
        .expect("status request");
    assert_eq!(
        request_json(status)["args"],
        json!({"waitSeconds": 45}),
        "the loop waits 45 seconds per status call"
    );
}
