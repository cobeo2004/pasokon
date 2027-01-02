use std::time::Duration;

use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{Desk, expect_error, setup};

async fn changed_project() -> Desk {
    let desk = setup().await;
    desk.host_write("a.txt", b"old");
    desk.host_write("b.txt", b"keep");
    desk.sync_ok().await;
    desk.host_write("a.txt", b"new content");
    desk
}

#[tokio::test]
async fn cancel_in_each_step_leaves_workspace_byte_for_byte() {
    let _limits = patient_limits().await;
    for step in ["begin", "list", "compare", "parts", "unpack"] {
        let desk = changed_project().await;
        let before = desk.snapshot();
        let mut hold = match step {
            "begin" => desk.fake.hold_op("begin"),
            "list" => desk.fake.hold_upload("list.json"),
            "compare" => desk.fake.hold_op("compare"),
            "parts" => desk.fake.hold_upload("/parts/0000"),
            _ => desk.fake.hold_op("unpack"),
        };
        let task = desk.spawn_sync("agent-a");
        hold.wait_entered().await;
        let take = desk.take().await;
        assert_eq!(take.status, 200, "take in {step}: {}", take.text());
        let response = task.await.expect("sync task");
        expect_error(&response, 409, "human_in_control", "Human is in control.");
        hold.release();
        crate::support::wait_until(
            || async {
                let cleanup = desk
                    .fake
                    .requests()
                    .iter()
                    .any(|request| request["op"] == json!("cleanup"));
                (cleanup && desk.snapshot() == before).then_some(())
            },
            Duration::from_secs(20),
        )
        .await;
        assert_eq!(desk.snapshot(), before, "workspace changed in {step}");
        let cleanup = desk
            .fake
            .requests()
            .iter()
            .any(|request| request["op"] == json!("cleanup"));
        assert!(cleanup, "no cleanup request in {step}");
    }
}

#[tokio::test]
async fn cancel_during_commit_lets_commit_finish_and_keeps_the_busy_guard() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"old");
    desk.host_write("b.txt", b"keep");
    desk.sync_ok().await;
    desk.host_write("a.txt", b"new content");
    let mut hold = desk.fake.hold_op("commit");
    let task = desk.spawn_sync("agent-a");
    hold.wait_entered().await;

    let second = desk.sync().await;
    expect_error(&second, 409, "space_busy", "The space is busy.");

    let take = desk.take().await;
    assert_eq!(take.status, 200, "take: {}", take.text());
    let response = task.await.expect("sync task");
    expect_error(&response, 409, "human_in_control", "Human is in control.");
    assert_eq!(desk.guest_read("a.txt"), b"old");

    hold.release();
    crate::support::wait_until(
        || async {
            let entries = std::fs::read_dir(desk.guest.join(".pasokon"))
                .map(|entries| {
                    entries
                        .flatten()
                        .any(|entry| entry.file_name().to_string_lossy().starts_with("stage-"))
                })
                .unwrap_or(false);
            (desk.guest_read("a.txt") == b"new content" && !entries).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(desk.guest_read("b.txt"), b"keep");
    assert_eq!(desk.synced()["state"], json!("done"));
    let entries: Vec<String> = std::fs::read_dir(desk.guest.join(".pasokon"))
        .expect("pasokon dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        entries.iter().all(|name| !name.starts_with("stage-")),
        "stage left: {entries:?}"
    );
}

#[tokio::test]
async fn another_agent_gets_space_busy_while_a_sync_runs() {
    let _limits = patient_limits().await;
    let desk = changed_project().await;
    let mut hold = desk.fake.hold_op("compare");
    let task = desk.spawn_sync("agent-a");
    hold.wait_entered().await;
    let other = desk.sync_for(desk.id, "agent-b").await;
    expect_error(&other, 409, "space_busy", "The space is busy.");
    hold.release();
    let result = task.await.expect("task");
    assert_eq!(result.status, 200, "{}", result.text());
}

#[tokio::test]
async fn caller_gone_cleans_the_stage_and_leaves_the_workspace() {
    let _limits = patient_limits().await;
    let desk = changed_project().await;
    let before = desk.snapshot();
    let mut hold = desk.fake.hold_op("compare");
    let payload = json!({
        "space": {"id": desk.id.to_string()},
        "agent": {"id": "agent-a", "label": "Agent"},
        "args": {}
    })
    .to_string();
    let bytes = crate::http::encode(
        "POST",
        "/v1/agent/tools/project_sync",
        &desk.harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = crate::http::open_and_send(desk.harness.port(), &bytes).await;
    hold.wait_entered().await;
    drop(stream);
    crate::support::wait_until(
        || async {
            let cleaned = desk
                .fake
                .requests()
                .iter()
                .any(|request| request["op"] == json!("cleanup"));
            (cleaned && desk.snapshot() == before).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    hold.release();
    assert_eq!(desk.snapshot(), before);
}
