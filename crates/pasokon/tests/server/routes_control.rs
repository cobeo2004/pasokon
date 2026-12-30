use pasokon_core::State;

use super::support::{assert_json, error_body, make_space};

#[tokio::test]
async fn workspace_paths_resolve_when_they_exist_and_keep_missing_paths() {
    let harness = super::support::start().await;
    let root = harness.dir.path().join("workspace");
    std::fs::create_dir_all(&root).expect("make workspace dir");
    let canonical = std::fs::canonicalize(&root).expect("canonical root");
    let dotted = format!("{}/.", root.display());
    for (name, workspace_id, path) in [
        ("One", "w-one", dotted.clone()),
        (
            "Two",
            "w-two",
            "/definitely/missing/pasokon/path".to_string(),
        ),
    ] {
        let body = serde_json::json!({
            "name": name,
            "workspace": {"id": workspace_id, "name": "Work", "path": path},
        })
        .to_string();
        let response = harness.op("POST", "/v1/operator/spaces", &body).await;
        assert_eq!(response.status, 200, "body: {}", response.text());
    }
    let text = std::fs::read_to_string(harness.dir.path().join("state.json")).expect("state saved");
    let state = State::load(&text).expect("state loads");
    let paths: Vec<String> = state
        .spaces
        .values()
        .filter_map(|record| record.binding.as_ref().map(|binding| binding.path.clone()))
        .collect();
    assert!(paths.contains(&canonical.to_string_lossy().into_owned()));
    assert!(paths.contains(&"/definitely/missing/pasokon/path".to_string()));
}

#[tokio::test]
async fn take_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let id = make_space(&harness, "Take").await;
    let response = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_json(
        &response,
        200,
        &serde_json::json!({
            "lease": {
                "owner": "human",
                "epoch": 2,
                "since": 1_000_000,
                "request": null
            },
            "saved": true
        }),
    );

    let stopped = make_space(&harness, "Stopped").await;
    harness
        .hub
        .stop(stopped)
        .await
        .expect("stop starts")
        .wait()
        .await
        .expect("stop finishes");
    let response = harness
        .op("POST", &format!("/v1/operator/spaces/{stopped}/take"), "{}")
        .await;
    assert_json(
        &response,
        409,
        &error_body("space_not_running", "The space is not running."),
    );
}

#[tokio::test]
async fn take_reports_a_start_error_without_hiding_the_lease() {
    let harness = super::support::start().await;
    let id = make_space(&harness, "Paused").await;
    harness
        .hub
        .pause(id, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    let other = make_space(&harness, "Other").await;
    assert_ne!(id, other);
    harness
        .hub
        .set_limits(pasokon_core::Limits {
            max_running: 1,
            ..pasokon_core::Limits::default()
        })
        .expect("set limits");
    let response = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let body = response.json();
    assert_eq!(body["lease"]["owner"], "human");
    assert_eq!(body["saved"], true);
    assert!(body["startError"]["code"].is_string());
    assert!(body["startError"]["message"].is_string());
}

#[tokio::test]
async fn hand_back_success_and_refusal_are_exact() {
    let harness = super::support::start().await;
    let id = make_space(&harness, "Hand").await;
    harness.hub.take(id).await.expect("take");
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            r#"{"epoch":2,"note":""}"#,
        )
        .await;
    assert_json(
        &response,
        200,
        &serde_json::json!({
            "lease": {"owner": "agent", "epoch": 3, "agent": null}
        }),
    );

    harness.hub.take(id).await.expect("take again");
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            r#"{"epoch":1,"note":"nope"}"#,
        )
        .await;
    assert_json(
        &response,
        409,
        &error_body("stale_lease", "The lease has changed."),
    );
}
