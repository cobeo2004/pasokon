use pasokon::backend::SpaceRuntime;
use pasokon::backend::fake::FakeBackend;
use pasokon_core::{Binding, Guest, Power, Runtime, SpaceId};

use super::support::{assert_json, error_body};

fn add_orphan(fake: &FakeBackend, id: SpaceId, runtime_id: &str) {
    fake.add(SpaceRuntime {
        runtime: Runtime {
            runtime_id: runtime_id.to_string(),
            name: id.container_name(),
            power: Power::Running,
            created_at: Some(1_000_000),
        },
        memory_mb: 2048,
    });
}

#[tokio::test]
async fn orphan_reattach_success_and_refusal_are_exact() {
    let (harness, fake) = super::support::start_fake().await;
    let orphan_id = SpaceId::from_bytes([7u8; 8]);
    add_orphan(&fake, orphan_id, "rt-7");
    harness.hub.refresh().await;

    let response = harness
        .op(
            "POST",
            "/v1/operator/orphans/rt-7/run",
            r#"{"op":"reattach","name":"Old Desk"}"#,
        )
        .await;
    assert_json(
        &response,
        200,
        &serde_json::json!({"spaceId": orphan_id.to_string()}),
    );

    let response = harness
        .op(
            "POST",
            "/v1/operator/orphans/missing/run",
            r#"{"op":"stop"}"#,
        )
        .await;
    assert_json(
        &response,
        404,
        &error_body("space_not_found", "Space not found."),
    );
}

#[tokio::test]
async fn orphan_stop_and_delete_are_exact() {
    let (harness, fake) = super::support::start_fake().await;
    let one = SpaceId::from_bytes([8u8; 8]);
    let two = SpaceId::from_bytes([9u8; 8]);
    add_orphan(&fake, one, "rt-8");
    add_orphan(&fake, two, "rt-9");
    harness.hub.refresh().await;

    let response = harness
        .op("POST", "/v1/operator/orphans/rt-8/run", r#"{"op":"stop"}"#)
        .await;
    assert_json(&response, 200, &serde_json::json!({"spaceId": null}));

    let response = harness
        .op(
            "POST",
            "/v1/operator/orphans/rt-9/run",
            r#"{"op":"delete"}"#,
        )
        .await;
    assert_json(&response, 200, &serde_json::json!({"spaceId": null}));

    let response = harness
        .op(
            "POST",
            "/v1/operator/orphans/rt-9/run",
            r#"{"op":"reattach"}"#,
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "The request is not valid."),
    );
}

#[tokio::test]
async fn workspace_sync_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let binding = Binding {
        workspace_id: "w1".to_string(),
        name: "Work".to_string(),
        path: "/work".to_string(),
    };
    let (id, handle) = harness
        .hub
        .create("Bound", Guest::Linux, Some(binding))
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");

    let body = r#"{"workspaces":[],"complete":true}"#;
    let response = harness
        .op("POST", "/v1/operator/workspaces/sync", body)
        .await;
    assert_json(
        &response,
        200,
        &serde_json::json!({"removed": [id.to_string()]}),
    );

    let bad = r#"{"workspaces":[{"id":"w2","name":"Two","path":"rel"}],"complete":false}"#;
    let response = harness
        .op("POST", "/v1/operator/workspaces/sync", bad)
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "Workspace path must be absolute."),
    );
}

#[tokio::test]
async fn workspace_removed_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let binding = Binding {
        workspace_id: "w1".to_string(),
        name: "Work".to_string(),
        path: "/work".to_string(),
    };
    let (id, handle) = harness
        .hub
        .create("Bound", Guest::Linux, Some(binding))
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");

    let response = harness
        .op("POST", "/v1/operator/workspaces/removed", r#"{"id":"w1"}"#)
        .await;
    assert_json(
        &response,
        200,
        &serde_json::json!({"spaceId": id.to_string()}),
    );

    let response = harness
        .op("POST", "/v1/operator/workspaces/removed", "{}")
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "The request is not valid."),
    );
}

#[tokio::test]
async fn settings_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let response = harness
        .op("PUT", "/v1/operator/settings", r#"{"maxRunning":4}"#)
        .await;
    assert_json(&response, 200, &serde_json::json!({}));
    assert_eq!(harness.hub.snapshot().max_running, 4);

    let response = harness
        .op("PUT", "/v1/operator/settings", r#"{"memoryMb":1024}"#)
        .await;
    assert_json(&response, 200, &serde_json::json!({}));
    let snapshot = harness.hub.snapshot();
    assert_eq!(
        snapshot.max_running,
        pasokon_core::Limits::default().max_running
    );

    let response = harness
        .op("PUT", "/v1/operator/settings", r#"{"memoryMb":100}"#)
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "memory_mb must be between 1024 and 16384."),
    );
}

#[tokio::test]
async fn settings_take_the_sync_limits_in_camel_case_and_check_their_bounds() {
    let harness = super::support::start().await;
    for body in [
        r#"{"syncMaxBytes":1048576,"syncMaxFiles":1}"#,
        r#"{"syncMaxBytes":1073741824,"syncMaxFiles":50000}"#,
    ] {
        let response = harness.op("PUT", "/v1/operator/settings", body).await;
        assert_json(&response, 200, &serde_json::json!({}));
    }
    let response = harness
        .op(
            "PUT",
            "/v1/operator/settings",
            r#"{"syncMaxBytes":1048575}"#,
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "sync_max_bytes must be between 1048576 and 1073741824.",
        ),
    );
    let response = harness
        .op("PUT", "/v1/operator/settings", r#"{"syncMaxFiles":0}"#)
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "sync_max_files must be between 1 and 50000.",
        ),
    );
    let response = harness
        .op(
            "PUT",
            "/v1/operator/settings",
            r#"{"syncMaxBytes":1073741825}"#,
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "sync_max_bytes must be between 1048576 and 1073741824.",
        ),
    );
    let response = harness
        .op("PUT", "/v1/operator/settings", r#"{"syncMaxFiles":50001}"#)
        .await;
    assert_json(
        &response,
        400,
        &error_body(
            "invalid_input",
            "sync_max_files must be between 1 and 50000.",
        ),
    );
}
