use std::time::{Duration, Instant};

use serde_json::json;

use crate::support::agent;
use crate::support::harness;
use crate::support::{harness::Harness, video_packet};
use pasokon_core::SpaceId;

async fn move_mouse(harness: &Harness, id: SpaceId, x: f64, y: f64) {
    let response = harness
        .tool_id("move_mouse", id, json!({"x": x, "y": y}))
        .await;
    assert_eq!(response.status, 200, "move: {}", response.text());
}

async fn wait_tasks(harness: &Harness, expected: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        if harness.server.agent_tasks() == expected {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "agent tasks: {}",
            harness.server.agent_tasks()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn another_space_and_a_second_viewer_get_no_old_actions() {
    let harness = harness::start().await;
    let a = harness.create_space("A").await;
    let b = harness.create_space("B").await;

    move_mouse(&harness, a, 10.0, 10.0).await;
    assert_eq!(harness.server.agent_tasks(), 0);

    let (mut first, first_id) = agent::open(&harness, a).await;
    move_mouse(&harness, a, 640.0, 400.0).await;
    let action = agent::one(&mut first).await;
    assert_eq!(action["seq"], 1);
    assert_eq!(action["kind"], "move");

    let (mut second, second_id) = agent::open(&harness, b).await;
    assert_ne!(first_id, second_id);
    wait_tasks(&harness, 1).await;

    move_mouse(&harness, a, 320.0, 200.0).await;
    assert!(
        agent::next_actions(&mut second, Duration::from_millis(150))
            .await
            .is_none(),
        "an action on another Space shows nothing"
    );
    move_mouse(&harness, b, 320.0, 200.0).await;
    let action = agent::one(&mut second).await;
    assert_eq!(action["seq"], 1);
    assert_eq!(action["x"], json!(0.25));
    assert_eq!(action["y"], json!(0.25));

    let (mut third, third_id) = agent::open(&harness, b).await;
    assert_ne!(second_id, third_id);
    wait_tasks(&harness, 1).await;
    move_mouse(&harness, b, 960.0, 600.0).await;
    let action = agent::one(&mut third).await;
    assert_eq!(action["seq"], 1);
    assert_eq!(action["x"], json!(0.75));
    assert_eq!(action["y"], json!(0.75));

    let first_records = agent::record_until_ended(&mut first).await;
    let first_last = first_records.last().expect("ended");
    assert_eq!(first_last.kind(), "ended");
    assert_eq!(first_last.why(), "replaced");
    let second_records = agent::record_until_ended(&mut second).await;
    let second_last = second_records.last().expect("ended");
    assert_eq!(second_last.kind(), "ended");
    assert_eq!(second_last.why(), "replaced");

    let pause = harness.hub.pause(b, false).await.expect("pause starts");
    let records = agent::record_until_ended(&mut third).await;
    let last = records.last().expect("ended");
    assert_eq!(last.kind(), "ended");
    assert_eq!(last.why(), "space_stopped");
    pause.wait().await.expect("pause finishes");
    wait_tasks(&harness, 0).await;
}

#[tokio::test]
async fn stopped_reader_does_not_slow_down_or_fail_calls() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (stream, _) = agent::open(&harness, id).await;

    let before_start = Instant::now();
    for _ in 0..5 {
        move_mouse(&harness, id, 640.0, 400.0).await;
    }
    let before_elapsed = before_start.elapsed();
    drop(stream);

    let after_start = Instant::now();
    for _ in 0..5 {
        move_mouse(&harness, id, 320.0, 200.0).await;
    }
    let after_elapsed = after_start.elapsed();
    assert!(
        after_elapsed <= before_elapsed + Duration::from_millis(150),
        "before {before_elapsed:?} after {after_elapsed:?}"
    );
}

#[tokio::test]
async fn hanging_display_request_does_not_slow_calls_and_leaves_no_place() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    let gate = harness.front.state.delay_displays();
    let started = Instant::now();
    move_mouse(&harness, id, 640.0, 400.0).await;
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(500),
        "the call waited for the display: {elapsed:?}"
    );
    let action = agent::one(&mut stream).await;
    assert_eq!(action["seq"], 1);
    assert_eq!(action["x"], json!(null));
    assert_eq!(action["y"], json!(null));
    assert_eq!(*harness.front.state.display_reads.lock().unwrap(), 1);

    move_mouse(&harness, id, 320.0, 200.0).await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["seq"], 2);
    assert_eq!(action["x"], json!(null));
    assert_eq!(action["y"], json!(null));
    assert_eq!(
        *harness.front.state.display_reads.lock().unwrap(),
        1,
        "a failed size is asked again only after 5 s"
    );
    gate.notify_one();
}

#[tokio::test]
async fn failed_or_zero_display_request_leaves_no_place_and_is_cached() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut stream, _) = agent::open(&harness, id).await;
    harness.front.state.fail_next_display(12);
    let started = Instant::now();
    move_mouse(&harness, id, 640.0, 400.0).await;
    assert!(started.elapsed() < Duration::from_millis(500));
    let action = agent::one(&mut stream).await;
    assert_eq!(action["x"], json!(null));
    assert_eq!(action["y"], json!(null));
    assert_eq!(*harness.front.state.display_reads.lock().unwrap(), 1);
    move_mouse(&harness, id, 320.0, 200.0).await;
    let action = agent::one(&mut stream).await;
    assert_eq!(action["seq"], 2);
    assert_eq!(action["x"], json!(null));
    assert_eq!(*harness.front.state.display_reads.lock().unwrap(), 1);

    let zero = harness::start().await;
    let zero_id = zero.create_space("Zero").await;
    zero.front.state.set_display_size(0.0, 0.0);
    let (mut zero_stream, _) = agent::open(&zero, zero_id).await;
    move_mouse(&zero, zero_id, 10.0, 10.0).await;
    let action = agent::one(&mut zero_stream).await;
    assert_eq!(action["x"], json!(null));
    assert_eq!(action["y"], json!(null));
}

#[tokio::test]
async fn opened_is_first_ended_is_last_and_frames_continue_with_actions() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let opened = stream.record().await.expect("opened");
    assert_eq!(opened.kind(), "opened");
    harness.front.media.wait_connections(1).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 11, true, b"key-1"));
    let frame = tokio::time::timeout(Duration::from_secs(3), stream.record())
        .await
        .expect("frame time")
        .expect("frame");
    assert_eq!(frame.kind(), "frame");
    assert_eq!(frame.payload, b"key-1");

    move_mouse(&harness, id, 640.0, 400.0).await;
    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 12, false, b"delta-1"));
    let mut got_agent = false;
    let mut got_frame = false;
    for _ in 0..2 {
        let record = tokio::time::timeout(Duration::from_secs(3), stream.record())
            .await
            .expect("record time")
            .expect("record");
        if record.kind() == "agent" {
            got_agent = true;
            assert_eq!(record.header["actions"][0]["kind"], "move");
            assert_eq!(record.header["actions"][0]["seq"], 1);
        } else {
            assert_eq!(record.kind(), "frame");
            assert_eq!(record.payload, b"delta-1");
            got_frame = true;
        }
    }
    assert!(got_agent && got_frame);

    harness
        .front
        .media
        .send_binary(0, video_packet(1, 960, 720, 13, false, b"delta-2"));
    let record = tokio::time::timeout(Duration::from_secs(3), stream.record())
        .await
        .expect("record time")
        .expect("record");
    assert_eq!(record.kind(), "frame");
    assert_eq!(record.payload, b"delta-2");

    let pause = harness.hub.pause(id, false).await.expect("pause starts");
    let records = agent::record_until_ended(&mut stream).await;
    let last = records.last().expect("ended");
    assert_eq!(last.kind(), "ended");
    assert_eq!(last.why(), "space_stopped");
    assert!(
        stream
            .next_within(Duration::from_millis(150))
            .await
            .is_none(),
        "nothing is sent after ended"
    );
    pause.wait().await.expect("pause finishes");
}
