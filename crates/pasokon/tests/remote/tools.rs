use std::time::Duration;

use pasokon_core::Owner;
use serde_json::json;

use crate::stream;
use crate::support::{Harness, TOKEN, mock_with_token};

#[tokio::test]
async fn agent_tools_takeover_person_input_and_viewer_work_on_a_remote_record() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;

    let response = h.tool("get_screen_size", id, json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["result"]["width"], 1280.0);
    assert_eq!(response.json()["result"]["height"], 800.0);

    let take = h
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "body: {}", take.text());
    let taken = take.json();
    assert_eq!(taken["lease"]["owner"], "human");
    let epoch = taken["lease"]["epoch"].as_u64().expect("epoch");

    let body = json!({"profile": "idle", "codecs": ["jpeg"]}).to_string();
    let mut viewer = stream::open_viewer(
        h.port(),
        &h.op_headers(),
        &format!("/v1/operator/spaces/{id}/viewer"),
        body.as_bytes(),
    )
    .await
    .expect_stream();
    let opened = viewer.record().await.expect("opened record");
    assert_eq!(opened.kind(), "opened");
    let viewer_id = opened.viewer_id().to_string();
    assert_eq!(viewer_id.len(), 32);

    let frame = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let record = viewer.record().await.expect("record");
            if record.kind() == "frame" {
                return record;
            }
        }
    })
    .await
    .expect("a still frame arrives");
    assert_eq!(frame.header["codec"], "jpeg");

    let input = json!({
        "epoch": epoch,
        "events": [{"kind": "move", "x": 0.5, "y": 0.5, "mods": []}],
    })
    .to_string();
    let response = h
        .op(
            "POST",
            &format!("/v1/operator/viewers/{viewer_id}/input"),
            &input,
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(
        mock.state
            .observed
            .pointer
            .lock()
            .expect("pointer lock")
            .iter()
            .any(|item| item.contains("Move(")),
        "person input never reached the remote mock"
    );

    let hand_back = h
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            &json!({"epoch": epoch, "note": ""}).to_string(),
        )
        .await;
    assert_eq!(hand_back.status, 200, "body: {}", hand_back.text());
    assert_eq!(hand_back.json()["lease"]["owner"], "agent");
    assert_eq!(h.view(id).lease.owner, Owner::Agent);
}
