use std::time::Duration;

use crate::support::front::{self, ShotReply};
use crate::support::{harness, video_packet};

#[tokio::test]
async fn stills_step_quality_then_dimension_and_profile_resets_size() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    harness.front.state.set_shot(|request| {
        if request.max_dimension > 720 {
            ShotReply::Ok {
                bytes: vec![7u8; 184_321],
                width: request.max_dimension as u32,
                height: 720,
            }
        } else {
            ShotReply::Ok {
                bytes: b"fits".to_vec(),
                width: request.max_dimension as u32,
                height: 540,
            }
        }
    });
    let mut stream = harness.open(id, "panel", &["jpeg"]).await.expect_stream();
    let viewer_id = stream
        .record()
        .await
        .expect("opened")
        .viewer_id()
        .to_string();
    let frame = stream.record().await.expect("first still");
    assert_eq!(frame.payload, b"fits");
    assert_eq!(frame.header["width"], 720);
    let shots = harness.front.state.screenshots.lock().unwrap().clone();
    let requests: Vec<(u64, u64)> = shots
        .iter()
        .map(|shot| (shot.max_dimension, shot.quality))
        .collect();
    assert_eq!(requests, vec![(960, 70), (960, 50), (960, 35), (720, 70)]);

    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/profile"),
            r#"{"profile":"tab"}"#,
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let frame = stream.record().await.expect("tab still");
    assert_eq!(frame.payload, b"fits");
    let shots = harness.front.state.screenshots.lock().unwrap().clone();
    assert!(
        shots
            .iter()
            .skip(4)
            .any(|shot| shot.max_dimension == 1600 && shot.quality == 70),
        "{shots:?}"
    );
    drop(stream);
}

#[tokio::test]
async fn stills_hold_same_bytes_back_until_two_seconds() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = std::sync::Arc::clone(&calls);
    harness.front.state.set_shot(move |_| {
        let index = counter.fetch_add(1, Ordering::SeqCst) + 1;
        ShotReply::Ok {
            bytes: if index <= 2 {
                b"same".to_vec()
            } else {
                b"different".to_vec()
            },
            width: 960,
            height: 720,
        }
    });
    let mut stream = harness.open(id, "panel", &["jpeg"]).await.expect_stream();
    stream.record().await.expect("opened");
    let first = stream.record().await.expect("first still");
    assert_eq!(first.payload, b"same");
    harness
        .front
        .state
        .wait(|state| (state.screenshot_count() >= 3).then_some(()))
        .await;
    let frame = stream.record().await.expect("different still");
    assert_eq!(frame.payload, b"different");
    let sent_at = std::time::Instant::now();
    harness.front.state.set_shot(|_| ShotReply::Ok {
        bytes: b"different".to_vec(),
        width: 960,
        height: 720,
    });
    let frame = stream
        .next_within(Duration::from_secs(3))
        .await
        .expect("same bytes after two seconds");
    assert_eq!(frame.payload, b"different");
    assert!(
        sent_at.elapsed() >= Duration::from_millis(1800),
        "same bytes were held until two seconds: {:?}",
        sent_at.elapsed()
    );
}

#[tokio::test]
async fn screenshot_failure_reopens_then_stream_failed() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    harness.front.state.set_shot(|_| ShotReply::Ok {
        bytes: b"ok".to_vec(),
        width: 960,
        height: 720,
    });
    let mut stream = harness.open(id, "panel", &["jpeg"]).await.expect_stream();
    stream.record().await.expect("opened");
    assert_eq!(stream.record().await.expect("first").payload, b"ok");
    harness.front.state.set_shot(|_| ShotReply::Error(14));
    let ended = tokio::time::timeout(Duration::from_secs(5), stream.record())
        .await
        .expect("three reopens finish in time")
        .expect("ended");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "stream_failed");
    assert!(harness.front.state.screenshot_count() >= 5);
}

#[tokio::test]
async fn stop_gives_space_stopped_in_video_and_stills() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut still = harness.open(id, "idle", &["jpeg"]).await.expect_stream();
    still.record().await.expect("opened");
    still.record().await.expect("still");
    let stop = harness.hub.stop(id).await.expect("stop starts");
    stop.wait().await.expect("stop finishes");
    let ended = still.record().await.expect("ended");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "space_stopped");

    let start = harness.hub.start(id).await.expect("start");
    start.wait().await.expect("start finishes");
    let mut video = harness.open(id, "panel", &["h264"]).await.expect_stream();
    video.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 1, true, b"key"));
    assert_eq!(video.record().await.expect("frame").payload, b"key");
    let stop = harness.hub.stop(id).await.expect("stop starts");
    stop.wait().await.expect("stop finishes");
    let ended = video.record().await.expect("ended");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "space_stopped");
}

#[tokio::test]
async fn stopped_space_is_not_started_by_opening() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let pause = harness.hub.pause(id, false).await.expect("pause");
    pause.wait().await.expect("pause finishes");
    let calls_before = harness.fake.calls();
    let response = harness.open(id, "panel", &["h264"]).await.expect_error();
    assert_eq!(response.status, 409);
    assert_eq!(response.json()["error"]["code"], "space_not_running");
    assert_eq!(harness.fake.calls(), calls_before);
    let _ = front::OpenMode::Ok;
}
