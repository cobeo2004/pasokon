use std::time::Duration;

use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{expect_error, setup};
use crate::support::wait_until;

#[tokio::test]
async fn person_project_routes_check_shapes_auth_and_unknown_spaces() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let project = desk.project_view().await;
    assert!(project.is_object(), "{project}");
    for field in ["synced", "manifest", "job", "ready", "server", "failure"] {
        assert!(project.get(field).is_some(), "missing {field}: {project}");
    }
    assert_eq!(project["synced"], json!(null));
    assert_eq!(project["job"], json!(null));
    assert_eq!(project["ready"], json!(false));
    assert_eq!(project["server"], json!(null));
    assert_eq!(project["failure"], json!(null));

    let target = format!("/v1/operator/spaces/{}/project/run", desk.id);
    for body in [
        json!({"op": "nope", "workspace": null}),
        json!({"op": "sync"}),
        json!({"op": "sync", "workspace": null}),
        json!({"op": "stop", "workspace": desk.workspace_json()}),
        json!({"op": "dismiss", "workspace": desk.workspace_json()}),
        json!({"op": "sync", "workspace": desk.workspace_json(), "extra": true}),
    ] {
        let response = desk.harness.op("POST", &target, &body.to_string()).await;
        expect_error(&response, 400, "invalid_input", "The request is not valid.");
    }

    let bad = json!({"id": "ws-1", "name": "W", "path": "relative"});
    let response = desk.project_run("sync", bad).await;
    expect_error(
        &response,
        400,
        "invalid_input",
        "Workspace path must be absolute.",
    );

    let other = json!({"id": "other", "name": "Other", "path": desk.host.to_string_lossy()});
    let response = desk.project_run("sync", other).await;
    expect_error(
        &response,
        400,
        "invalid_input",
        "This computer belongs to another workspace.",
    );

    let body = json!({"op": "sync", "workspace": desk.workspace_json()}).to_string();
    let response = crate::http::request(
        desk.harness.port(),
        "POST",
        &target,
        &desk.harness.agent_headers(),
        body.as_bytes(),
    )
    .await;
    expect_error(&response, 401, "unauthorized", "Unauthorized.");

    let missing = SpaceId::from_bytes([9; 8]);
    let response = desk
        .project_run_for(missing, "sync", desk.workspace_json())
        .await;
    expect_error(&response, 404, "space_not_found", "Space not found.");

    for (op, workspace) in [
        ("cancel", json!(null)),
        ("dismiss", json!(null)),
        ("stop", json!(null)),
    ] {
        let response = desk.project_run(op, workspace).await;
        assert_eq!(response.status, 200, "{op}: {}", response.text());
        assert_eq!(response.text(), "{}");
    }
    let output = desk.project_output().await;
    assert_eq!(output.status, 200);
    assert_eq!(output.json(), json!({"lines": [], "truncated": false}));
}

#[tokio::test]
async fn a_client_that_hangs_up_does_not_end_a_person_run() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    let mut upload_hold = desk.fake.hold_upload("list.json");
    let body = json!({"op": "sync", "workspace": desk.workspace_json()}).to_string();
    let request = crate::http::encode(
        "POST",
        &format!("/v1/operator/spaces/{}/project/run", desk.id),
        &desk.harness.op_headers(),
        body.as_bytes(),
    );
    let port = desk.harness.port();
    let stream = std::net::TcpStream::connect(("127.0.0.1", port));
    if let Ok(mut stream) = stream {
        use std::io::Write;
        let _ = stream.write_all(&request);
        let _ = stream.flush();
        upload_hold.wait_entered().await;
        drop(stream);
    }
    upload_hold.release();
    wait_until(
        || async {
            let project = desk.project_view().await;
            (project["synced"]["workspace"]["id"] == json!("ws-1")).then_some(())
        },
        Duration::from_secs(20),
    )
    .await;
    let project = desk.project_view().await;
    assert_eq!(project["job"], Value::Null);
    assert_eq!(project["synced"]["workspace"]["name"], json!("Workspace"));
    assert!(project["synced"]["workspace"].get("path").is_none());
    assert_eq!(project["synced"]["files"], json!(1));
    assert_eq!(project["synced"]["bytes"], json!(1));
}
