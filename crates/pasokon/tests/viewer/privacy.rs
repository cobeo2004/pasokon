use std::process::Command;

use serde_json::json;

use crate::support::front::ShotReply;
use crate::support::harness;

const MARKER: &str = "VIEWER_PRIVATE_MARKER_9f3c";

#[test]
fn viewer_never_logs_keys_ticket_or_picture() {
    if std::env::var_os("PASOKON_VIEWER_PRIVACY_CHILD").is_some() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(child_body());
        return;
    }
    let executable = std::env::current_exe().expect("current test binary");
    let output = Command::new(executable)
        .arg("--exact")
        .arg("privacy::viewer_never_logs_keys_ticket_or_picture")
        .arg("--nocapture")
        .env("PASOKON_VIEWER_PRIVACY_CHILD", "1")
        .output()
        .expect("run child test");
    assert!(
        output.status.success(),
        "child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains(MARKER));
    assert!(!String::from_utf8_lossy(&output.stderr).contains(MARKER));
}

async fn child_body() {
    let harness = harness::start().await;
    harness.front.state.set_ticket_marker(MARKER);
    harness.front.state.set_shot(|_| ShotReply::Ok {
        bytes: format!("picture-{MARKER}").into_bytes(),
        width: 960,
        height: 720,
    });
    let id = harness.create_space("Desk").await;
    let epoch = harness.take(id).await;
    let mut stream = harness.open(id, "idle", &["jpeg"]).await.expect_stream();
    let opened = stream.record().await.expect("opened");
    let viewer_id = opened.viewer_id().to_string();
    let opened_text = serde_json::to_string(&opened.header).expect("header");
    assert!(!opened_text.contains(MARKER));
    let frame = stream.record().await.expect("still");
    assert_eq!(frame.payload, format!("picture-{MARKER}").into_bytes());
    assert!(
        !serde_json::to_string(&frame.header)
            .expect("header")
            .contains(MARKER)
    );

    let response = harness
        .input(
            &viewer_id,
            epoch,
            json!([{
                "kind": "key",
                "key": "Enter",
                "code": MARKER,
                "down": true,
                "repeat": false,
                "mods": [],
            }]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(!response.text().contains(MARKER));

    let too_long = format!("{MARKER}{}", "k".repeat(80));
    let response = harness
        .input(
            &viewer_id,
            epoch,
            json!([{
                "kind": "key",
                "key": too_long,
                "code": MARKER,
                "down": true,
                "repeat": false,
                "mods": [],
            }]),
        )
        .await;
    assert_eq!(response.status, 400, "body: {}", response.text());
    assert!(!response.text().contains(MARKER));

    let response = harness
        .op("POST", &format!("/v1/operator/store/{MARKER}"), "{}")
        .await;
    assert_eq!(response.status, 404);
    assert!(!response.text().contains(MARKER));

    drop(stream);
}
