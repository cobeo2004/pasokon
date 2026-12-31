use std::time::Duration;

use crate::support::{harness, video_packet};

#[tokio::test]
async fn session_starting_without_a_key_requests_one_key() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 1, false, b"delta-1"));
    tokio::time::timeout(
        Duration::from_secs(2),
        harness
            .front
            .state
            .wait(|state| (state.keyframes.lock().unwrap().len() == 1).then_some(())),
    )
    .await
    .expect("one key request");
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 2, false, b"delta-2"));
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 3, true, b"key"));
    let frame = stream.record().await.expect("key frame");
    assert_eq!(frame.payload, b"key");
    assert!(frame.key());
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(harness.front.state.keyframes.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn size_change_without_a_key_requests_one_key() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 1, true, b"key-1"));
    assert_eq!(stream.record().await.expect("first key").payload, b"key-1");
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 800, 600, 2, false, b"size-delta"));
    tokio::time::timeout(
        Duration::from_secs(2),
        harness
            .front
            .state
            .wait(|state| (state.keyframes.lock().unwrap().len() == 1).then_some(())),
    )
    .await
    .expect("one key request");
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 800, 600, 3, true, b"key-2"));
    let frame = tokio::time::timeout(Duration::from_secs(2), stream.record())
        .await
        .expect("frame within 2 s")
        .expect("frame");
    assert_eq!(frame.payload, b"key-2");
    assert!(frame.key());
    assert_eq!(frame.epoch(), 2);
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(harness.front.state.keyframes.lock().unwrap().len(), 1);
}
