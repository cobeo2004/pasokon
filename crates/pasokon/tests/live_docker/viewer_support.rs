//! Helpers for the live viewer test.
#![allow(dead_code)]

use std::time::{Duration, Instant};

use cua_spacesd_client::SpacesdClient;
use pasokon_core::SpaceId;
use serde_json::{Value, json};

use crate::http;
use crate::tools::op;

pub(crate) const FORM_TITLE: &str = "CUA Fixture Form";

pub(crate) async fn open_stream(
    port: u16,
    token: &str,
    id: SpaceId,
    profile: &str,
) -> (crate::viewer_stream::ViewerSocket, String) {
    let body = json!({"profile": profile, "codecs": ["h264", "jpeg"]}).to_string();
    let target = format!("/v1/operator/spaces/{id}/viewer");
    match crate::viewer_stream::open_viewer(
        port,
        &http::headers(port, token),
        &target,
        body.as_bytes(),
    )
    .await
    {
        crate::viewer_stream::OpenResult::Stream(mut stream) => {
            let opened = stream.record().await.expect("opened record");
            assert_eq!(opened.kind(), "opened");
            (stream, opened.viewer_id().to_string())
        }
        crate::viewer_stream::OpenResult::Error(response) => {
            panic!("open failed: {} {}", response.status, response.text())
        }
    }
}

pub(crate) async fn measure(
    stream: &mut crate::viewer_stream::ViewerSocket,
    seconds: u64,
    max_dimension: u32,
) -> (usize, u32, u32) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut frames = 0usize;
    let mut first_key = true;
    let mut max_width = 0u32;
    let mut max_height = 0u32;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(left, stream.record()).await {
            Ok(Some(record)) => {
                let header = &record.header;
                let payload = &record.payload;
                assert_eq!(header["type"], "frame", "{header}");
                assert_eq!(header["codec"], "h264");
                let width = header["width"].as_u64().unwrap_or(0) as u32;
                let height = header["height"].as_u64().unwrap_or(0) as u32;
                assert!(width > 0 && height > 0, "{header}");
                assert!(width.max(height) <= max_dimension, "{header}");
                assert!(!payload.is_empty());
                if frames == 0 {
                    first_key = header["key"].as_bool().unwrap_or(false);
                }
                frames += 1;
                max_width = max_width.max(width);
                max_height = max_height.max(height);
            }
            _ => break,
        }
    }
    assert!(frames > 0, "no frames in {seconds}s");
    assert!(first_key, "the first frame must be a key frame");
    (frames, max_width, max_height)
}

pub(crate) async fn form_window(raw: &SpacesdClient) -> (Value, f64, f64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(list) = raw
            .windows()
            .list_windows(cua_spacesd_client::pb::ListWindowsRequest::default())
            .await
            && let Some(window) = list
                .into_inner()
                .windows
                .into_iter()
                .find(|w| w.title == FORM_TITLE)
            && let Some(bounds) = window.bounds
        {
            let id = window.r#ref.map(|r| r.id).unwrap_or_default();
            return (Value::String(id), bounds.x, bounds.y);
        }
        assert!(Instant::now() < deadline, "form window did not appear");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub(crate) async fn form_log(raw: &SpacesdClient) -> Vec<Value> {
    let bytes = raw
        .download_vec("/tmp/cua-fixtures/form.jsonl")
        .await
        .unwrap_or_default();
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

pub(crate) async fn wait_entry(raw: &SpacesdClient, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let log = form_log(raw).await;
        let last = log
            .iter()
            .rev()
            .find(|event| event["type"] == "entry_changed")
            .and_then(|event| event["text"].as_str())
            .unwrap_or("");
        if last == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "entry was {last:?}, expected {expected:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub(crate) fn key(key: &str, code: &str, down: bool, repeat: bool) -> Value {
    json!({"kind":"key","key":key,"code":code,"down":down,"repeat":repeat,"mods":[]})
}

pub(crate) async fn send(port: u16, token: &str, viewer_id: &str, epoch: u64, events: Value) {
    let response = op(
        port,
        token,
        "POST",
        &format!("/v1/operator/viewers/{viewer_id}/input"),
        json!({"epoch": epoch, "events": events}),
    )
    .await;
    assert_eq!(response.status, 200, "input: {}", response.text());
}

pub(crate) async fn clear_entry(port: u16, token: &str, viewer_id: &str, epoch: u64) {
    let events = json!([
        key("Control", "ControlLeft", true, false),
        key("a", "KeyA", true, false),
        key("a", "KeyA", false, false),
        key("Control", "ControlLeft", false, false),
        key("Backspace", "Backspace", true, false),
        key("Backspace", "Backspace", false, false),
    ]);
    send(port, token, viewer_id, epoch, events).await;
}
