use std::time::Duration;

use crate::support::front::ShotReply;
use crate::support::{harness, video_packet};

#[tokio::test]
async fn profile_change_reopens_to_idle_and_back() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let opened = stream.record().await.expect("opened");
    let viewer_id = opened.viewer_id().to_string();
    harness.front.media.wait_connections(1).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 1, true, b"key"));
    assert_eq!(stream.record().await.expect("key").payload, b"key");

    harness.front.state.set_shot(|_| ShotReply::Ok {
        bytes: b"still-1".to_vec(),
        width: 960,
        height: 720,
    });
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/profile"),
            r#"{"profile":"idle"}"#,
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let frame = stream.record().await.expect("still");
    assert_eq!(frame.header["codec"], "jpeg");
    assert_eq!(frame.payload, b"still-1");
    assert!(frame.key());
    assert_eq!(frame.epoch(), 2);
    assert_eq!(harness.front.state.screenshot_count(), 1);
    let shot = harness.front.state.screenshots.lock().unwrap()[0].clone();
    assert_eq!(shot.quality, 70);
    assert_eq!(shot.max_dimension, 960);
    assert!(shot.include_cursor);
    assert_eq!(shot.format, 2);
    harness
        .front
        .state
        .wait(|state| (state.close_count() >= 1).then_some(()))
        .await;

    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/profile"),
            r#"{"profile":"panel"}"#,
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    harness
        .front
        .state
        .wait(|state| (state.opens.lock().unwrap().len() == 2).then_some(()))
        .await;
    harness.front.media.wait_connections(2).await;
    harness
        .front
        .media
        .send_binary(1, video_packet(1, 960, 720, 2, true, b"key-2"));
    let frame = stream.record().await.expect("video again");
    assert_eq!(frame.header["codec"], "h264");
    assert_eq!(frame.payload, b"key-2");
    assert_eq!(frame.epoch(), 3);
}

#[tokio::test]
async fn second_open_replaces_the_first() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut first = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let first_id = first
        .record()
        .await
        .expect("opened one")
        .viewer_id()
        .to_string();
    harness.front.media.wait_connections(1).await;

    let mut second = harness.open(id, "tab", &["h264"]).await.expect_stream();
    let second_id = second
        .record()
        .await
        .expect("opened two")
        .viewer_id()
        .to_string();
    assert_ne!(first_id, second_id);
    let ended = first.record().await.expect("first ended");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "replaced");
    harness.front.media.wait_connections(2).await;
    let opens = harness.front.state.opens.lock().unwrap().clone();
    assert_eq!(opens[1].max_dimension, 1600);
    assert_eq!(opens[1].max_fps, 15);
    assert_eq!(opens[1].bitrate_kbps, 4000);
    drop(second);
}

#[tokio::test]
async fn pause_gives_space_stopped_and_watching_is_not_activity() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let before = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == id)
        .expect("space")
        .last_active_at;
    harness.clock.advance(5_000);
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 1, true, b"key"));
    stream.record().await.expect("frame");
    let after = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == id)
        .expect("space")
        .last_active_at;
    assert_eq!(before, after);

    let pause = harness.hub.pause(id, false).await.expect("pause starts");
    pause.wait().await.expect("pause finishes");
    let ended = stream.record().await.expect("ended");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "space_stopped");
}

#[tokio::test]
async fn stopped_space_is_refused_and_not_started() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let pause = harness.hub.pause(id, false).await.expect("pause");
    pause.wait().await.expect("pause finishes");
    let response = harness.open(id, "panel", &["h264"]).await.expect_error();
    assert_eq!(response.status, 409);
    assert_eq!(response.json()["error"]["code"], "space_not_running");
    assert_eq!(
        response.json()["error"]["message"],
        "The space is not running."
    );
}

#[tokio::test]
async fn never_answering_open_gives_backend_failed_after_eight_seconds() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .front
        .state
        .set_open_mode(crate::support::front::OpenMode::Hold);
    let open = tokio::spawn({
        let port = harness.port();
        let headers = harness.op_headers();
        async move {
            crate::support::stream::open_viewer(
                port,
                &headers,
                &format!("/v1/operator/spaces/{id}/viewer"),
                br#"{"profile":"panel","codecs":["h264"]}"#,
            )
            .await
        }
    });
    harness
        .front
        .state
        .wait(|state| (state.open_count() == 1).then_some(()))
        .await;
    assert!(!open.is_finished(), "the open must still be waiting");
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(8)).await;
    let response = open.await.expect("open task").expect_error();
    assert_eq!(response.status, 500);
    assert_eq!(response.json()["error"]["code"], "backend_failed");
}

#[tokio::test]
async fn caller_gone_closes_the_media_session() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    harness.front.media.wait_connections(1).await;
    drop(stream);
    harness
        .front
        .state
        .wait(|state| (state.close_count() >= 1).then_some(()))
        .await;
    assert_eq!(harness.front.state.closes.lock().unwrap()[0], "media-1");
}
