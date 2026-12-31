use std::time::{Duration, Instant};

use serde_json::json;

use super::support::assert_json;
use super::support::epoch::start_with_pause_hold;
use super::support::wait_until;
use super::support::{agent, error_body};
use pasokon_core::Owner;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn person_takes_control_while_a_call_waits_for_a_busy_space() {
    let (harness, backend) = start_with_pause_hold().await;
    let id = harness.create_space("Desk").await;
    let pause = harness.hub.pause(id, false).await.expect("pause starts");
    backend.entered().await;

    let body = json!({
        "space": {"id": id.to_string()},
        "agent": agent("agent-a", "Agent A"),
        "args": {"x": 1, "y": 2},
        "epoch": 1
    })
    .to_string();
    let port = harness.port();
    let headers = harness.agent_headers();
    let call = tokio::spawn(async move {
        super::http::request(
            port,
            "POST",
            "/v1/agent/tools/click",
            &headers,
            body.as_bytes(),
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        !call.is_finished(),
        "the call should wait for the busy Space"
    );

    let hub = std::sync::Arc::clone(&harness.hub);
    let take = tokio::spawn(async move { hub.take(id).await });
    wait_until(
        || async {
            harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == id)
                .filter(|space| space.lease.owner == Owner::Human)
                .map(|_| ())
        },
        Duration::from_secs(2),
    )
    .await;

    let started = Instant::now();
    let response = tokio::time::timeout(Duration::from_secs(1), call)
        .await
        .expect("the call is refused at once")
        .expect("join call");
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_json(
        &response,
        409,
        &error_body("human_in_control", "Human is in control."),
    );
    assert!(harness.observed_pointer().is_empty());

    backend.release();
    let _ = pause.wait().await;
    let _ = take.await;
}
