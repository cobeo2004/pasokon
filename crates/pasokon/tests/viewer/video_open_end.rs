use std::time::Duration;

use crate::support::harness;
use crate::support::stream::ViewerSocket;

async fn reopen_silently(
    harness: &harness::Harness,
    id: pasokon_core::SpaceId,
) -> (ViewerSocket, String) {
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let viewer_id = stream
        .record()
        .await
        .expect("opened")
        .viewer_id()
        .to_string();
    harness.front.media.wait_connections(1).await;
    harness.front.media.silence_next_handshakes(1);
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/profile"),
            r#"{"profile":"tab"}"#,
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    harness
        .front
        .state
        .wait(|state| (state.open_count() >= 2).then_some(()))
        .await;
    harness.front.media.wait_silent(1).await;
    (stream, viewer_id)
}

#[tokio::test]
async fn caller_gone_during_a_silent_handshake_closes_media() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (stream, _) = reopen_silently(&harness, id).await;
    drop(stream);
    tokio::time::timeout(
        Duration::from_secs(3),
        harness.front.state.wait(|state| {
            state
                .closes
                .lock()
                .unwrap()
                .iter()
                .any(|session| session == "media-2")
                .then_some(())
        }),
    )
    .await
    .expect("CloseMedia arrives within 3 s");
}

#[tokio::test]
async fn pause_during_a_silent_handshake_ends_space_stopped() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = reopen_silently(&harness, id).await;
    let pause = harness.hub.pause(id, false).await.expect("pause starts");
    let ended = tokio::time::timeout(Duration::from_secs(3), stream.record())
        .await
        .expect("ended within 3 s")
        .expect("ended record");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "space_stopped");
    pause.wait().await.expect("pause finishes");
}

#[tokio::test]
async fn second_open_during_a_silent_handshake_ends_replaced() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut first, _) = reopen_silently(&harness, id).await;
    let mut second = harness.open(id, "panel", &["h264"]).await.expect_stream();
    assert_eq!(second.record().await.expect("opened").kind(), "opened");
    let ended = tokio::time::timeout(Duration::from_secs(3), first.record())
        .await
        .expect("ended within 3 s")
        .expect("ended record");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "replaced");
    tokio::time::timeout(
        Duration::from_secs(3),
        harness.front.state.wait(|state| {
            state
                .closes
                .lock()
                .unwrap()
                .iter()
                .any(|session| session == "media-2")
                .then_some(())
        }),
    )
    .await
    .expect("CloseMedia arrives within 3 s");
    drop(second);
}

#[tokio::test]
async fn unanswered_handshake_counts_as_a_failure() {
    let harness = harness::start_with_request_timeout(Duration::from_millis(100)).await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let viewer_id = stream
        .record()
        .await
        .expect("opened")
        .viewer_id()
        .to_string();
    harness.front.media.wait_connections(1).await;
    harness.front.media.silence_next_handshakes(usize::MAX);
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/profile"),
            r#"{"profile":"tab"}"#,
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let ended = tokio::time::timeout(Duration::from_secs(5), stream.record())
        .await
        .expect("ended within 5 s")
        .expect("ended record");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "stream_failed");
    assert!(
        harness.front.state.open_count() >= 5,
        "opens: {}",
        harness.front.state.open_count()
    );
}
