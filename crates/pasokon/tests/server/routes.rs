use pasokon_core::SpaceId;

use super::support::{assert_json, error_body, make_space};

#[tokio::test]
async fn snapshot_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let response = harness
        .request("GET", "/v1/operator/snapshot", &headers, "")
        .await;
    assert_json(
        &response,
        200,
        &serde_json::json!({
            "version": 1,
            "snapshot": {
                "spaces": [],
                "orphans": [],
                "running": 0,
                "maxRunning": 5,
                "backendError": null,
                "stateSetAside": false
            }
        }),
    );

    let response = harness
        .request("GET", "/v1/operator/snapshot?waitMs=30001", &headers, "")
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "The request is not valid."),
    );
}

#[tokio::test]
async fn agent_info_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let response = harness
        .request("GET", "/v1/agent/info", &harness.agent_headers(), "")
        .await;
    assert_json(
        &response,
        200,
        &serde_json::json!({"version": "0.1.0", "protocol": 1}),
    );
    let response = harness
        .request("GET", "/v1/agent/info", &harness.op_headers(), "")
        .await;
    assert_json(&response, 401, &error_body("unauthorized", "Unauthorized."));
}

#[tokio::test]
async fn create_space_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let response = harness
        .op(
            "POST",
            "/v1/operator/spaces",
            r#"{"name":"Desk","workspace":null}"#,
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let body = response.json();
    let id = body
        .get("spaceId")
        .and_then(|value| value.as_str())
        .expect("spaceId string");
    assert!(SpaceId::parse(id).is_ok());
    assert_json(&response, 200, &serde_json::json!({"spaceId": id}));

    let response = harness
        .op(
            "POST",
            "/v1/operator/spaces",
            r#"{"name":"Desk","workspace":{"id":"w1","name":"Work","path":"relative/path"}}"#,
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "Workspace path must be absolute."),
    );
}

#[tokio::test]
async fn run_space_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let id = make_space(&harness, "Run").await;
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/run"),
            r#"{"op":"stop"}"#,
        )
        .await;
    assert_json(&response, 200, &serde_json::json!({}));

    let response = harness
        .op(
            "POST",
            "/v1/operator/spaces/0000000000000000/run",
            r#"{"op":"start"}"#,
        )
        .await;
    assert_json(
        &response,
        404,
        &error_body("space_not_found", "Space not found."),
    );
}

#[tokio::test]
async fn run_supports_every_operation() {
    let harness = super::support::start().await;
    let id = make_space(&harness, "Ops").await;
    for (op, expected) in [
        ("suspend", "suspended"),
        ("resume", "running"),
        ("restart", "running"),
        ("stop", "stopped"),
        ("start", "running"),
        ("reset", "running"),
        ("keep", "running"),
    ] {
        let response = harness
            .op(
                "POST",
                &format!("/v1/operator/spaces/{id}/run"),
                &serde_json::json!({"op": op}).to_string(),
            )
            .await;
        assert_json(&response, 200, &serde_json::json!({}));
        if op != "keep" {
            super::support::wait_for(
                || async {
                    let view = harness
                        .hub
                        .snapshot()
                        .spaces
                        .into_iter()
                        .find(|space| space.id == id);
                    match view {
                        Some(view) => match (&view.status, op, expected) {
                            (pasokon::daemon::SpaceStatus::Busy { .. }, _, _) => None,
                            (_, "suspend", "suspended") => {
                                matches!(view.status, pasokon::daemon::SpaceStatus::Paused { .. })
                                    .then_some(())
                            }
                            (_, _, "running") => {
                                matches!(view.status, pasokon::daemon::SpaceStatus::Running)
                                    .then_some(())
                            }
                            (_, _, "stopped") => {
                                matches!(view.status, pasokon::daemon::SpaceStatus::Stopped)
                                    .then_some(())
                            }
                            _ => None,
                        },
                        None => None,
                    }
                },
                std::time::Duration::from_secs(5),
            )
            .await;
        }
    }
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/run"),
            r#"{"op":"delete"}"#,
        )
        .await;
    assert_json(&response, 200, &serde_json::json!({}));
    super::support::wait_for(
        || async {
            harness
                .hub
                .snapshot()
                .spaces
                .iter()
                .all(|space| space.id != id)
                .then_some(())
        },
        std::time::Duration::from_secs(5),
    )
    .await;
}
