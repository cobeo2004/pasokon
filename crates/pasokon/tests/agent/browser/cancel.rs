use std::time::{Duration, Instant};

use cua_spacesd_client::testing::{Fault, FaultProxy};
use serde_json::json;

use crate::http;
use crate::support::browser::HeldHelper;
use crate::support::calls::{body, spawn_tool};
use crate::support::grpc_web;
use crate::support::{assert_json, error_body, wait_until};

#[tokio::test]
async fn browser_take_pause_close_and_caller_gone_kill_the_helper() {
    for mode in ["take", "pause", "close", "caller"] {
        let harness = super::support::start().await;
        let id = harness.create_space("Desk").await;
        let held = HeldHelper::start().await;
        let client = grpc_web::client(&held.url()).await;
        harness.fake.set_client(id, client);
        let response_task = if mode == "caller" {
            let payload = body(&id.to_string(), "a", json!({"url": "http://example.test/"}));
            let bytes = http::encode(
                "POST",
                "/v1/agent/tools/browser_open",
                &harness.agent_headers(),
                payload.as_bytes(),
            );
            let stream = http::open_and_send(harness.port(), &bytes).await;
            wait_helper(&held).await;
            drop(stream);
            None
        } else {
            let task = spawn_tool(
                harness.port(),
                harness.agent_headers(),
                "browser_open",
                body(&id.to_string(), "a", json!({"url": "http://example.test/"})),
            );
            wait_helper(&held).await;
            Some(task)
        };
        let expected = match mode {
            "take" => {
                let started = Instant::now();
                let take = harness
                    .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
                    .await;
                assert_eq!(take.status, 200, "body: {}", take.text());
                assert!(
                    started.elapsed() < Duration::from_millis(500),
                    "take took {:?}",
                    started.elapsed()
                );
                error_body("human_in_control", "Human is in control.")
            }
            "pause" => {
                harness
                    .hub
                    .pause(id, false)
                    .await
                    .expect("pause")
                    .wait()
                    .await
                    .expect("paused");
                error_body("space_not_running", "The space is not running.")
            }
            "close" => {
                harness.hub.close(Duration::from_secs(2)).await;
                error_body("daemon_not_running", "pasokon is closing.")
            }
            _ => json!(null),
        };
        if let Some(task) = response_task {
            let response = task.await.expect("task");
            assert_json(&response, 409, &expected);
        }
        wait_until(
            || async { (held.signal_count() > 0).then_some(()) },
            Duration::from_secs(3),
        )
        .await;
        let tag = held.tag().expect("start tag");
        assert!(!tag.is_empty());
        let signals = held.signals.lock().unwrap().clone();
        assert!(
            grpc_web::contains(&signals[0], tag.as_bytes()),
            "kill names the helper tag"
        );
    }
}

async fn wait_helper(held: &HeldHelper) {
    wait_until(
        || async {
            let closed = held.closes.load(std::sync::atomic::Ordering::SeqCst);
            (held.start_count() > 0 && closed > 0).then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
}

#[tokio::test]
async fn browser_take_answers_within_500ms_when_kill_cannot_finish() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let held = HeldHelper::start().await;
    let proxy = FaultProxy::start(held.addr()).await;
    let client = grpc_web::client(&proxy.url()).await;
    harness.fake.set_client(id, client);
    let task = spawn_tool(
        harness.port(),
        harness.agent_headers(),
        "browser_open",
        body(&id.to_string(), "a", json!({"url": "http://example.test/"})),
    );
    wait_helper(&held).await;
    proxy.set(Fault::Latency(Duration::from_millis(1500)));
    let started = Instant::now();
    let outcome = tokio::time::timeout(Duration::from_millis(600), harness.hub.take(id))
        .await
        .expect("take stays bounded")
        .expect("take succeeds");
    assert!(outcome.epoch > 1);
    assert!(started.elapsed() < Duration::from_millis(600));
    proxy.set(Fault::Pass);
    let response = tokio::time::timeout(Duration::from_millis(1500), task)
        .await
        .expect("browser call ends")
        .expect("task");
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    wait_until(
        || async { (held.signal_count() > 0).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
}
