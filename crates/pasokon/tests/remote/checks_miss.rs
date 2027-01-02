use std::sync::atomic::Ordering;
use std::time::Duration;

use pasokon::daemon::SpaceStatus;
use serde_json::json;

use crate::support::{Harness, TOKEN, mock_with_token};
use crate::wait::wait_until;

async fn round(h: &Harness) {
    h.clock.advance(15_000);
    h.hub.tick(h.clock.now_ms()).await;
    wait_until(
        || async { (!h.hub.remote_round_running()).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
}

#[tokio::test]
async fn one_miss_keeps_it_running_the_second_ends_it_and_it_comes_back() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;
    let task = h.spawn_tool(
        "exec",
        id,
        json!({"command": "sleep 300000", "timeoutSeconds": 600}),
    );
    wait_until(
        || async {
            (mock.state.last_pid().is_some() && !mock.state.started_processes().is_empty())
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
    assert!(!task.is_finished());

    mock.state.refuse_capabilities.store(true, Ordering::SeqCst);
    round(&h).await;
    assert_eq!(h.status(id), SpaceStatus::Running);
    assert!(!task.is_finished(), "one miss ended a running call");

    round(&h).await;
    assert_eq!(
        h.status(id),
        SpaceStatus::Failed {
            message: "The computer is not answering.".to_string(),
        }
    );
    let response = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .expect("the call ends")
        .expect("join");
    assert_eq!(response.status, 409, "body: {}", response.text());
    let body = response.json();
    assert_eq!(body["error"]["code"], "space_not_running");
    assert_eq!(body["error"]["message"], "The space is not running.");

    mock.state
        .refuse_capabilities
        .store(false, Ordering::SeqCst);
    round(&h).await;
    assert_eq!(h.status(id), SpaceStatus::Running);
}
