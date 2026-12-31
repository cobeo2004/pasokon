use std::time::Duration;

use crate::support::front::WsStep;
use crate::support::{harness, video_packet};

#[tokio::test]
async fn key_request_without_keyframe_reopens_after_two_seconds() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 1, true, b"key"));
    stream.record().await.expect("key");

    let over = vec![1u8; 184_321];
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 2, false, &over));
    harness
        .front
        .state
        .wait(|state| (state.keyframes.lock().unwrap().len() == 1).then_some(()))
        .await;
    tokio::time::pause();
    assert_eq!(harness.front.state.open_count(), 1);
    tokio::time::advance(Duration::from_secs(1)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(harness.front.state.open_count(), 1);
    tokio::time::advance(Duration::from_secs(1)).await;
    harness
        .front
        .state
        .wait(|state| (state.open_count() == 2).then_some(()))
        .await;
    harness.front.media.wait_connections(2).await;
    harness
        .front
        .media
        .send_binary(1, video_packet(1, 960, 720, 3, true, b"key-2"));
    let frame = stream.record().await.expect("new session key");
    assert_eq!(frame.payload, b"key-2");
    assert_eq!(frame.epoch(), 2);
}

#[tokio::test]
async fn three_reopens_then_stream_failed() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    harness.front.media.push_script(vec![WsStep::Close]);
    harness.front.media.push_script(vec![WsStep::Close]);
    harness.front.media.push_script(vec![WsStep::Close]);
    harness.front.media.close(0);
    let ended = match tokio::time::timeout(Duration::from_secs(3), stream.record()).await {
        Ok(Some(record)) => record,
        other => panic!(
            "no ended: timed_out={} opens={} conns={} closes={}",
            other.is_err(),
            harness.front.state.open_count(),
            harness.front.media.connection_count(),
            harness.front.state.close_count()
        ),
    };
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "stream_failed");
    assert_eq!(harness.front.state.open_count(), 4);
    assert_eq!(harness.front.media.connection_count(), 4);
    harness
        .front
        .state
        .wait(|state| (state.close_count() >= 4).then_some(()))
        .await;
}

#[tokio::test]
async fn daemon_stop_gives_closing() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    harness.server.stop();
    let ended = stream.record().await.expect("ended");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "closing");
}

#[tokio::test]
async fn slow_reader_drops_until_key_without_breaking_the_stream() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    let big = vec![9u8; 180_000];
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 1, true, b"key-first"));
    let frame = stream.record().await.expect("first key");
    assert_eq!(frame.payload, b"key-first");
    for index in 0..40u64 {
        harness
            .front
            .media
            .send_binary(0, video_packet(1, 960, 720, index + 2, false, &big));
    }
    harness
        .front
        .state
        .wait(|state| (!state.keyframes.lock().unwrap().is_empty()).then_some(()))
        .await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 99, true, b"resume-key"));
    let mut saw_resume = false;
    for _ in 0..64 {
        let Some(frame) = stream.next_within(Duration::from_secs(2)).await else {
            break;
        };
        if frame.kind() != "frame" {
            break;
        }
        assert!(frame.payload.len() <= 184_320);
        if frame.payload == b"resume-key" {
            assert!(frame.key());
            saw_resume = true;
            break;
        }
    }
    assert!(saw_resume, "the stream resumed at a key frame");
}
