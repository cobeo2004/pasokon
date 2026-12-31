use std::time::{Duration, Instant};

use cua_spacesd_client::SpacesdClient;
use cua_spacesd_client::testing::FaultProxy;
use serde_json::json;

use super::http;
use super::support::calls::{body, sleep_task, wait_killed, wait_pid};
use super::support::{assert_json, error_body, wait_until};

#[tokio::test]
async fn exec_take_pause_close_and_caller_gone_kill_midway() {
    // take
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = sleep_task(&harness, id).await;
    let pid = wait_pid(&harness).await;
    let started = Instant::now();
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    assert!(started.elapsed() < Duration::from_millis(500));
    let response = task.await.expect("task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    wait_killed(&harness, pid).await;
    assert!(harness.mock.state.process_end(pid).is_some());

    // pause
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = sleep_task(&harness, id).await;
    let pid = wait_pid(&harness).await;
    harness
        .hub
        .pause(id, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    let response = task.await.expect("task");
    assert_json(
        &response,
        409,
        &error_body("space_not_running", "The space is not running."),
    );
    wait_killed(&harness, pid).await;

    // close
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let task = sleep_task(&harness, id).await;
    let pid = wait_pid(&harness).await;
    harness.hub.close(Duration::from_secs(2)).await;
    let response = task.await.expect("task");
    assert_json(
        &response,
        409,
        &error_body("daemon_not_running", "pasokon is closing."),
    );
    wait_killed(&harness, pid).await;

    // caller leaves
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let payload = body(
        &id.to_string(),
        "agent-a",
        json!({"command": "sleep 300000", "timeoutSeconds": 600}),
    );
    let bytes = http::encode(
        "POST",
        "/v1/agent/tools/exec",
        &harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    let pid = wait_pid(&harness).await;
    drop(stream);
    wait_killed(&harness, pid).await;
}

#[tokio::test]
async fn exec_take_answers_within_500ms_when_kill_cannot_finish() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = FaultProxy::start(harness.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    harness.fake.set_client(id, client);
    let task = sleep_task(&harness, id).await;
    let pid = wait_pid(&harness).await;
    proxy.set(cua_spacesd_client::testing::Fault::Latency(
        Duration::from_millis(1_500),
    ));
    let started = Instant::now();
    let outcome = tokio::time::timeout(Duration::from_millis(600), harness.hub.take(id))
        .await
        .expect("take stays bounded")
        .expect("take succeeds");
    assert!(outcome.epoch > 1);
    assert!(started.elapsed() < Duration::from_millis(600));
    proxy.set(cua_spacesd_client::testing::Fault::Pass);
    let response = tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("exec ends")
        .expect("task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    wait_until(
        || async { harness.mock.state.process_end(pid).is_some().then_some(()) },
        Duration::from_secs(3),
    )
    .await;
}
