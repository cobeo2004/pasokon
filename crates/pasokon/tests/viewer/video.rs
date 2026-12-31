use crate::support::front::WsReceived;
use crate::support::{harness, video_packet};

#[tokio::test]
async fn opened_then_key_frame_first_and_epoch_rises() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness
        .open(id, "panel", &["h264", "jpeg"])
        .await
        .expect_stream();
    let opened = stream.record().await.expect("opened");
    assert_eq!(opened.kind(), "opened");
    assert_eq!(opened.viewer_id().len(), 32);
    assert!(opened.payload.is_empty());

    harness.front.media.wait_connections(1).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 11, false, b"delta-before-key"));
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 12, true, b"key-1"));
    let frame = stream.record().await.expect("key frame");
    assert_eq!(frame.kind(), "frame");
    assert_eq!(frame.payload, b"key-1");
    assert!(frame.key());
    assert_eq!(frame.epoch(), 1);
    assert_eq!(frame.header["codec"], "h264");
    assert_eq!(frame.header["width"], 960);
    assert_eq!(frame.header["height"], 720);
    assert_eq!(frame.header["timestampUs"], 12);

    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 13, false, b"delta-2"));
    let frame = stream.record().await.expect("delta");
    assert_eq!(frame.payload, b"delta-2");
    assert!(!frame.key());
    assert_eq!(frame.epoch(), 1);

    harness
        .front
        .media
        .send_binary(0, video_packet(1, 800, 600, 14, false, b"size-delta"));
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 800, 600, 15, true, b"size-key"));
    let frame = stream.record().await.expect("size key");
    assert_eq!(frame.payload, b"size-key");
    assert_eq!(frame.epoch(), 2);

    harness
        .front
        .media
        .send_binary(0, video_packet(2, 800, 600, 16, false, b"codec-delta"));
    harness
        .front
        .media
        .send_binary(0, video_packet(2, 800, 600, 17, true, b"codec-key"));
    let frame = stream.record().await.expect("codec key");
    assert_eq!(frame.payload, b"codec-key");
    assert_eq!(frame.epoch(), 3);

    let opens = harness.front.state.opens.lock().unwrap().clone();
    assert_eq!(opens.len(), 1);
    assert_eq!(opens[0].display_id, "primary");
    assert_eq!(opens[0].codecs, vec![1]);
    assert_eq!(opens[0].max_fps, 12);
    assert_eq!(opens[0].max_dimension, 960);
    assert_eq!(opens[0].bitrate_kbps, 2000);
    assert_eq!(opens[0].policy, 1);
    assert_eq!(opens[0].ticket_ttl_seconds, 30);
    assert!(!opens[0].audio);
    assert!(!opens[0].prefer_quic);
    assert!(!opens[0].disable_video);

    harness.front.media.send_ping(0, b"ping-1");
    let received = harness.front.media.wait_received(0, 1).await;
    assert!(received.contains(&WsReceived::Pong(b"ping-1".to_vec())));

    drop(stream);
    harness
        .front
        .state
        .wait(|state| (state.close_count() >= 1).then_some(()))
        .await;
    assert!(
        harness
            .front
            .state
            .closes
            .lock()
            .unwrap()
            .contains(&"media-1".to_string())
    );
}

#[tokio::test]
async fn size_limit_drops_until_key_and_two_drops_step_down() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;

    let exact = vec![1u8; 184_320];
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 1, true, &exact));
    let frame = stream.record().await.expect("exact limit");
    assert_eq!(frame.payload.len(), 184_320);

    let over = vec![2u8; 184_321];
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 2, false, &over));
    harness
        .front
        .state
        .wait(|state| (state.keyframes.lock().unwrap().len() == 1).then_some(()))
        .await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 3, false, b"small-delta"));
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 4, true, b"next-key"));
    let frame = stream.record().await.expect("key after drop");
    assert_eq!(frame.payload, b"next-key");
    assert!(frame.key());

    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 5, true, &over));
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 6, true, &over));
    harness
        .front
        .state
        .wait(|state| (state.opens.lock().unwrap().len() == 2).then_some(()))
        .await;
    let opens = harness.front.state.opens.lock().unwrap().clone();
    assert_eq!(opens[1].max_dimension, 720);
    assert_eq!(opens[1].bitrate_kbps, 1000);
    assert_eq!(opens[1].max_fps, 12);
}

#[tokio::test]
async fn key_route_asks_once_and_waits_for_a_key() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let viewer_id = stream
        .record()
        .await
        .expect("opened")
        .viewer_id()
        .to_string();
    harness.front.media.wait_connections(1).await;
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/key"),
            "{}",
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json(), serde_json::json!({}));
    harness
        .front
        .state
        .wait(|state| (state.keyframes.lock().unwrap().len() == 1).then_some(()))
        .await;
    let again = harness
        .op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/key"),
            "{}",
        )
        .await;
    assert_eq!(again.status, 200, "body: {}", again.text());
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(harness.front.state.keyframes.lock().unwrap().len(), 1);
    let refused = harness
        .op(
            "POST",
            "/v1/operator/viewers/00000000000000000000000000000000/key",
            "{}",
        )
        .await;
    assert_eq!(refused.status, 404);
    assert_eq!(refused.json()["error"]["code"], "viewer_gone");
    assert_eq!(
        refused.json()["error"]["message"],
        "The picture was closed."
    );
}

#[tokio::test]
async fn guard_and_bad_viewer_body_are_refused() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let target = format!("/v1/operator/spaces/{id}/viewer");
    let body = br#"{"profile":"panel","codecs":["h264"]}"#;
    let response = harness
        .op(
            "POST",
            "/v1/operator/viewers/00000000000000000000000000000000/input",
            r#"{"epoch":1,"events":[]}"#,
        )
        .await;
    assert_eq!(response.status, 404);
    let mut wrong = harness.op_headers();
    wrong[1].1 = "Bearer nope".to_string();
    let response = crate::http::request(harness.port(), "POST", &target, &wrong, body).await;
    assert_eq!(response.status, 401);
    let mut origin = harness.op_headers();
    origin.push(("Origin".to_string(), "http://example.test".to_string()));
    let response = crate::http::request(harness.port(), "POST", &target, &origin, body).await;
    assert_eq!(response.status, 403);
    let response = harness
        .op("POST", &target, r#"{"profile":"panel","codecs":["aac"]}"#)
        .await;
    assert_eq!(response.status, 400);
    assert_eq!(response.json()["error"]["code"], "invalid_input");
    let response = harness
        .op("POST", &target, r#"{"profile":"panel","codecs":[]}"#)
        .await;
    assert_eq!(response.status, 400);
}
