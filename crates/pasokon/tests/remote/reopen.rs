use std::time::Duration;

use pasokon::daemon::{Hub, SpaceStatus};
use pasokon_core::{ErrorCode, Guest, SpaceId};

use crate::support::{Harness, TOKEN, limits, mock_with_token};
use crate::wait::wait_until;

fn status_of(hub: &Hub, id: SpaceId) -> SpaceStatus {
    hub.snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space")
        .status
}

fn failed(message: &str) -> SpaceStatus {
    SpaceStatus::Failed {
        message: message.to_string(),
    }
}

#[tokio::test]
async fn a_reopened_hub_waits_for_its_token_and_checks_new_tokens() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;
    let hub = h.reopen(limits()).await;
    assert_eq!(status_of(&hub, id), failed("Waiting for its token."));

    hub.set_remote_token(id, Some(TOKEN))
        .await
        .expect("set token answers");
    wait_until(
        || async { (status_of(&hub, id) == SpaceStatus::Running).then_some(()) },
        Duration::from_secs(5),
    )
    .await;

    hub.set_remote_token(id, None).await.expect("clear token");
    assert_eq!(
        status_of(&hub, id),
        failed("Its token is missing. Remove this computer and add it again.")
    );

    hub.set_remote_token(id, Some("wrong-token"))
        .await
        .expect("set wrong token answers");
    wait_until(
        || async {
            (status_of(&hub, id) == failed("The computer refused the token.")).then_some(())
        },
        Duration::from_secs(5),
    )
    .await;

    hub.set_remote_token(id, Some(TOKEN))
        .await
        .expect("set token again answers");
    wait_until(
        || async { (status_of(&hub, id) == SpaceStatus::Running).then_some(()) },
        Duration::from_secs(5),
    )
    .await;

    let unknown = SpaceId::from_bytes(99u64.to_be_bytes());
    let error = hub.set_remote_token(unknown, None).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
    assert_eq!(error.message, "Space not found.");
    let (docker, handle) = hub
        .create("Docker", Guest::Linux, None)
        .await
        .expect("docker create starts");
    handle.wait().await.expect("docker create finishes");
    let error = hub.set_remote_token(docker, Some(TOKEN)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "This is not a remote computer.");
    let error = hub
        .set_remote_token(id, Some("bad token"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "The token is not valid.");

    let text = std::fs::read_to_string(h.state_path()).expect("state file");
    assert!(text.contains(&format!("{}/", mock.url())));
    assert!(!text.contains(TOKEN));
}

#[tokio::test]
async fn the_token_route_requires_the_field_and_operator_key() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;
    let target = format!("/v1/operator/spaces/{id}/token");
    let response = h
        .op("PUT", &target, &format!("{{\"token\":\"{TOKEN}\"}}"))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json(), serde_json::json!({}));
    let cleared = h.op("PUT", &target, "{\"token\":null}").await;
    assert_eq!(cleared.status, 200, "body: {}", cleared.text());
    assert_eq!(
        h.status(id),
        failed("Its token is missing. Remove this computer and add it again.")
    );
    for body in ["{}", "{\"token\":5}", "{\"token\":\"x\",\"other\":1}"] {
        let response = h.op("PUT", &target, body).await;
        assert_eq!(response.status, 400, "{body}: {}", response.text());
        assert_eq!(response.json()["error"]["code"], "invalid_input");
    }
    let agent = crate::http::request(
        h.port(),
        "PUT",
        &target,
        &h.agent_headers(),
        b"{\"token\":\"x\"}",
    )
    .await;
    assert_eq!(agent.status, 401);
}
