use pasokon_core::State;

use super::support::assert_json;

#[tokio::test]
async fn workspace_sync_rebinds_raw_id_to_identity_through_http() {
    let harness = super::support::start().await;
    let path = harness
        .dir
        .path()
        .join("work-one")
        .to_string_lossy()
        .into_owned();
    let raw_id = format!("project::{path}");
    let create = serde_json::json!({
        "name": "Bound",
        "workspace": {"id": raw_id, "name": "Old name", "path": path},
    })
    .to_string();
    let response = harness.op("POST", "/v1/operator/spaces", &create).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let space_id = response.json()["spaceId"]
        .as_str()
        .expect("spaceId")
        .to_string();

    let raw = serde_json::json!({
        "workspaces": [{"id": raw_id, "name": "Old name", "path": path}],
        "complete": false,
    })
    .to_string();
    let response = harness
        .op("POST", "/v1/operator/workspaces/sync", &raw)
        .await;
    assert_json(&response, 200, &serde_json::json!({"removed": []}));

    let identity = serde_json::json!({
        "workspaces": [{"id": "identity:key", "name": "New name", "path": path}],
        "complete": true,
    })
    .to_string();
    let response = harness
        .op("POST", "/v1/operator/workspaces/sync", &identity)
        .await;
    assert_json(&response, 200, &serde_json::json!({"removed": []}));

    let snapshot = harness.op("GET", "/v1/operator/snapshot", "").await;
    assert_eq!(snapshot.status, 200, "body: {}", snapshot.text());
    let body = snapshot.json();
    let space = &body["snapshot"]["spaces"][0];
    assert_eq!(space["id"], space_id);
    assert_eq!(
        space["workspace"],
        serde_json::json!({"id": "identity:key", "name": "New name"})
    );

    let text = std::fs::read_to_string(harness.dir.path().join("state.json")).expect("state saved");
    let saved = State::load(&text).expect("state loads");
    let binding = saved
        .spaces
        .values()
        .next()
        .and_then(|record| record.binding.as_ref())
        .expect("binding saved");
    assert_eq!(binding.workspace_id, "identity:key");
    assert_eq!(binding.name, "New name");
    assert_eq!(binding.path, path);
}
