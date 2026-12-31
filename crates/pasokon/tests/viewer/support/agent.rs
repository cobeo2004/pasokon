//! Helpers for reading agent pointer records from a viewer stream.
#![allow(dead_code)]

use std::time::Duration;

use pasokon_core::SpaceId;
use serde_json::Value;

use super::harness::Harness;
use super::stream::{Record, ViewerSocket};

pub async fn open(harness: &Harness, id: SpaceId) -> (ViewerSocket, String) {
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let opened = stream.record().await.expect("opened");
    assert_eq!(opened.kind(), "opened");
    let viewer_id = opened.viewer_id().to_string();
    (stream, viewer_id)
}

pub async fn next_actions(stream: &mut ViewerSocket, wait: Duration) -> Option<Vec<Value>> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            return None;
        }
        let record = match tokio::time::timeout(left, stream.record()).await {
            Ok(Some(record)) => record,
            Ok(None) | Err(_) => return None,
        };
        if record.kind() == "agent" {
            let actions = record.header["actions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            return Some(actions);
        }
        assert_eq!(
            record.kind(),
            "frame",
            "unexpected record: {}",
            record.header
        );
    }
}

pub async fn actions(stream: &mut ViewerSocket) -> Vec<Value> {
    next_actions(stream, Duration::from_secs(3))
        .await
        .expect("agent record")
}

pub async fn one(stream: &mut ViewerSocket) -> Value {
    let actions = actions(stream).await;
    assert_eq!(actions.len(), 1, "actions: {actions:?}");
    actions[0].clone()
}

pub async fn record_until_ended(stream: &mut ViewerSocket) -> Vec<Record> {
    let mut records = Vec::new();
    loop {
        let record = tokio::time::timeout(Duration::from_secs(3), stream.record())
            .await
            .expect("record time")
            .expect("record");
        let ended = record.kind() == "ended";
        records.push(record);
        if ended {
            return records;
        }
    }
}

pub async fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub fn push_answer(harness: &Harness, answer: Value) {
    harness
        .front
        .state
        .push_process_answer(serde_json::to_vec(&answer).expect("answer json"));
}

pub fn ok_answer(result: Value) -> Value {
    serde_json::json!({"ok": true, "result": result})
}
