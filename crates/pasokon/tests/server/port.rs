use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use pasokon::daemon::HostPorts;
use tempfile::TempDir;

use super::support::{assert_json, error_body, make_space};

fn script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
    let mut perms = std::fs::metadata(&path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod script");
    path
}

fn allowed(dir: &Path) -> HostPorts {
    HostPorts::with_limit(
        script(dir, "lsof", "printf 'p4242\\n'\nexit 0"),
        script(
            dir,
            "ps",
            "printf ' 4242 /opt/homebrew/bin/node\\n'\nexit 0",
        ),
        Duration::from_secs(5),
    )
}

#[tokio::test]
async fn put_port_opens_and_closes_and_snapshot_shows_host_port() {
    let (harness, fake) = super::support::start_fake().await;
    let tools = TempDir::new().expect("tools");
    harness.hub.set_host_ports(allowed(tools.path()));
    let id = make_space(&harness, "Desk").await;
    let before = harness.hub.version();
    let response = harness
        .op(
            "PUT",
            &format!("/v1/operator/spaces/{id}/port"),
            r#"{"port":5173}"#,
        )
        .await;
    assert_json(&response, 200, &serde_json::json!({}));
    assert_eq!(fake.host_port(id), Some(5173));
    assert!(harness.hub.version() > before);
    let response = harness.op("GET", "/v1/operator/snapshot", "").await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let snapshot = response.json();
    let space = snapshot["snapshot"]["spaces"]
        .as_array()
        .and_then(|spaces| spaces.iter().find(|space| space["id"] == id.to_string()))
        .expect("space in snapshot");
    assert_eq!(space["hostPort"], serde_json::json!(5173));

    let response = harness
        .op(
            "PUT",
            &format!("/v1/operator/spaces/{id}/port"),
            r#"{"port":null}"#,
        )
        .await;
    assert_json(&response, 200, &serde_json::json!({}));
    assert_eq!(fake.host_port(id), None);
    let response = harness.op("GET", "/v1/operator/snapshot", "").await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let snapshot = response.json();
    let space = snapshot["snapshot"]["spaces"]
        .as_array()
        .and_then(|spaces| spaces.iter().find(|space| space["id"] == id.to_string()))
        .expect("space in snapshot");
    assert_eq!(space["hostPort"], serde_json::json!(null));
}

#[tokio::test]
async fn put_port_refuses_bad_bodies_ranges_unknown_spaces_and_agent_tokens() {
    let (harness, fake) = super::support::start_fake().await;
    let tools = TempDir::new().expect("tools");
    harness.hub.set_host_ports(allowed(tools.path()));
    let id = make_space(&harness, "Desk").await;
    let headers = harness.op_headers();
    let target = format!("/v1/operator/spaces/{id}/port");
    for body in [
        "",
        "{}",
        r#"{"port":"5173"}"#,
        r#"{"port":5173.5}"#,
        r#"{"port":5173,"extra":1}"#,
        r#"{"port":-1}"#,
        r#"{"port":true}"#,
        r#"{"port":70000}"#,
        r#"{"port":null,"extra":1}"#,
    ] {
        let response = harness.request("PUT", &target, &headers, body).await;
        assert_eq!(
            response.status,
            400,
            "body {body:?} answered {}: {}",
            response.status,
            response.text()
        );
        assert_json(
            &response,
            400,
            &error_body("invalid_input", "The request is not valid."),
        );
    }
    let response = harness
        .request("PUT", &target, &headers, r#"{"port":80}"#)
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "The port must be from 1024 to 49151."),
    );
    let response = harness
        .request("PUT", &target, &headers, r#"{"port":2375}"#)
        .await;
    assert_json(
        &response,
        409,
        &error_body("port_blocked", "This port is reserved and can't be opened."),
    );
    let response = harness
        .request(
            "PUT",
            "/v1/operator/spaces/0000000000000000/port",
            &headers,
            r#"{"port":5173}"#,
        )
        .await;
    assert_json(
        &response,
        404,
        &error_body("space_not_found", "Space not found."),
    );
    let agent_headers = harness.agent_headers();
    let response = harness
        .request("PUT", &target, &agent_headers, r#"{"port":5173}"#)
        .await;
    assert_json(&response, 401, &error_body("unauthorized", "Unauthorized."));
    let response = harness
        .request("PUT", &target, &harness.op_headers(), r#"{"port":5173}"#)
        .await;
    assert_json(&response, 200, &serde_json::json!({}));
    assert_eq!(fake.host_port(id), Some(5173));
}

#[tokio::test]
async fn the_agent_tool_catalog_has_no_port_tool() {
    let tools = pasokon::catalog::table();
    assert!(tools.iter().all(|tool| !tool.name.contains("port")));
}
