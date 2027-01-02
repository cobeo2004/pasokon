use pasokon::backend::fake::Op;
use pasokon::daemon::SpaceStatus;
use pasokon_core::{Backend, Binding, CoreError, ErrorCode, Guest};
use serde_json::json;

use crate::support::{Harness, TOKEN, limits, mock_calls, mock_with_token};

#[tokio::test]
async fn create_works_while_docker_fails_and_at_the_limit() {
    let h = Harness::with_limits(limits()).await;
    let mock = mock_with_token(TOKEN).await;
    for index in 0..3 {
        h.create_docker(&format!("Docker {index}")).await;
    }
    assert_eq!(h.hub.snapshot().running, 3);
    h.fake.fail_next(
        Op::List,
        CoreError::new(ErrorCode::BackendFailed, "Docker is not answering."),
    );
    h.hub.refresh().await;
    assert_eq!(
        h.hub.snapshot().backend_error.as_deref(),
        Some("Docker is not answering.")
    );
    let calls_before = h.fake.calls().len();
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;
    assert_eq!(h.fake.calls().len(), calls_before);
    let view = h.view(id);
    assert_eq!(view.status, SpaceStatus::Running);
    assert_eq!(view.backend, Backend::Remote);
    assert_eq!(view.guest, Guest::Linux);
    assert_eq!(view.memory_mb, 0);
    let snapshot = h.hub.snapshot();
    assert_eq!(snapshot.running, 3);
    let state = h.saved_state().expect("state saved");
    let record = state.spaces.get(&id).expect("record saved");
    assert_eq!(record.backend, Backend::Remote);
    assert_eq!(record.guest, Guest::Linux);
    assert_eq!(
        record.remote_address.as_ref().expect("address").expose(),
        format!("{}/", mock.url())
    );
    assert_eq!(record.name, "Remote");
}

#[tokio::test]
async fn create_through_the_http_route_answers_the_same_space_id() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let body = json!({
        "name": "Remote desk",
        "workspace": null,
        "remote": {"url": mock.url(), "token": TOKEN},
    })
    .to_string();
    let response = h.op("POST", "/v1/operator/spaces", &body).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let id = response.json()["spaceId"]
        .as_str()
        .expect("spaceId")
        .to_string();
    assert_eq!(h.hub.snapshot().spaces.len(), 1);
    assert_eq!(
        h.view(pasokon_core::SpaceId::parse(&id).unwrap()).status,
        SpaceStatus::Running
    );
    let missing = h
        .op(
            "POST",
            "/v1/operator/spaces",
            &json!({"name": "Bad", "workspace": null, "remote": {"url": mock.url()}}).to_string(),
        )
        .await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json()["error"]["code"], "invalid_input");
    let extra = h
        .op(
            "POST",
            "/v1/operator/spaces",
            &json!({"name": "Bad", "workspace": null, "remote": {"url": mock.url(), "token": TOKEN, "x": 1}})
                .to_string(),
        )
        .await;
    assert_eq!(extra.status, 400);
}

#[tokio::test]
async fn bad_name_binding_and_repeated_address_make_no_network_call() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let url = mock.url();
    let before = mock_calls(&mock);
    let error = h
        .hub
        .create_remote("   ", None, &url, TOKEN)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(
        error.message,
        "Space name must be between 1 and 80 characters."
    );
    assert_eq!(mock_calls(&mock), before);

    let binding = Binding {
        workspace_id: "ws-1".to_string(),
        name: "Workspace".to_string(),
        path: "/work/one".to_string(),
    };
    let (_docker, handle) = h
        .hub
        .create("Docker", Guest::Linux, Some(binding.clone()))
        .await
        .expect("docker create starts");
    handle.wait().await.expect("docker create finishes");
    let error = h
        .hub
        .create_remote("Remote", Some(binding), &url, TOKEN)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "A space already exists for this workspace.");
    assert_eq!(mock_calls(&mock), before);

    let id = h.create_remote("Remote", &url, TOKEN).await;
    let after = mock_calls(&mock);
    let error = h
        .hub
        .create_remote("Remote again", None, &url, TOKEN)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "This computer is already in pasokon.");
    assert_eq!(mock_calls(&mock), after);
    assert_eq!(
        h.hub
            .snapshot()
            .spaces
            .iter()
            .filter(|v| v.id == id)
            .count(),
        1
    );
}

#[tokio::test]
async fn failed_create_saves_nothing() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let error = h
        .hub
        .create_remote("Remote", None, &mock.url(), "wrong-token")
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "The computer refused the token.");
    assert!(h.hub.snapshot().spaces.is_empty());
    assert!(h.saved_state().is_none_or(|state| state.spaces.is_empty()));

    let error = h
        .hub
        .create_remote(" ", None, &mock.url(), TOKEN)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(h.hub.snapshot().spaces.is_empty());
    assert!(h.saved_state().is_none_or(|state| state.spaces.is_empty()));
}
