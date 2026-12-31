use serde_json::json;

use super::results::check_result;
use super::support::{assert_json, error_body};

#[tokio::test]
async fn fs_list_sorts_one_level_and_stops_at_a_thousand() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .mock
        .state
        .put_file("/home/cua/dir/b.txt", b"bee".to_vec());
    harness
        .mock
        .state
        .put_file("/home/cua/dir/a.txt", b"a".to_vec());
    harness
        .mock
        .state
        .put_file("/home/cua/dir/sub/c.txt", b"see".to_vec());
    let response = harness
        .tool_id("fs_list", id, json!({"path": "/home/cua/dir"}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {
            "entries": [
                {"name": "a.txt", "type": "file", "size": 1, "modifiedAt": null},
                {"name": "b.txt", "type": "file", "size": 3, "modifiedAt": null},
                {"name": "sub", "type": "folder", "size": 0, "modifiedAt": null},
            ],
            "truncated": false,
        }}),
    );
    check_result("fs_list", &response.json()["result"]);
    assert_eq!(
        harness
            .mock
            .state
            .observed
            .run_as_of("ListDir", "/home/cua/dir"),
        vec!["".to_string()]
    );

    for index in 0..1000 {
        harness
            .mock
            .state
            .put_file(&format!("/home/cua/many/f{index:04}.txt"), Vec::new());
    }
    let response = harness
        .tool_id("fs_list", id, json!({"path": "/home/cua/many"}))
        .await;
    let result = response.json()["result"].clone();
    assert_eq!(result["entries"].as_array().expect("entries").len(), 1000);
    assert_eq!(result["truncated"], false);
    assert_eq!(result["entries"][0]["name"], "f0000.txt");
    assert_eq!(result["entries"][999]["name"], "f0999.txt");

    harness
        .mock
        .state
        .put_file("/home/cua/many/f1000.txt", Vec::new());
    let response = harness
        .tool_id("fs_list", id, json!({"path": "/home/cua/many"}))
        .await;
    let result = response.json()["result"].clone();
    assert_eq!(result["entries"].as_array().expect("entries").len(), 1000);
    assert_eq!(result["truncated"], true);
    assert_eq!(result["entries"][999]["name"], "f0999.txt");
}

#[tokio::test]
async fn fs_list_ends_after_twenty_pages_with_new_tokens() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let server = super::support::grpc_web::GrpcWebServer::start(move |path, _| {
        use super::support::grpc_web::{Reply, field_bytes, field_msg, field_varint};
        if path.ends_with("/Stat") {
            let mut entry = Vec::new();
            field_bytes(&mut entry, 1, b"dir");
            field_bytes(&mut entry, 2, b"/home/cua/dir");
            field_varint(&mut entry, 3, 2);
            let mut response = Vec::new();
            field_msg(&mut response, 1, &entry);
            return Reply::ok(vec![response]);
        }
        if path.ends_with("/ListDir") {
            let page = counted.fetch_add(1, Ordering::SeqCst) + 1;
            let mut response = Vec::new();
            field_bytes(&mut response, 2, format!("page-{page}").as_bytes());
            return Reply::ok(vec![response]);
        }
        Reply::error(12)
    })
    .await;
    let client = super::support::grpc_web::client(&server.url()).await;
    harness.fake.set_client(id, client);
    let response = harness
        .tool_id("fs_list", id, json!({"path": "/home/cua/dir"}))
        .await;
    assert_json(
        &response,
        200,
        &json!({"result": {"entries": [], "truncated": true}}),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 20);
}

#[tokio::test]
async fn fs_list_repeated_page_token_is_backend_failed() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let server = super::support::grpc_web::GrpcWebServer::start(move |path, _| {
        use super::support::grpc_web::{Reply, field_bytes, field_msg, field_varint};
        if path.ends_with("/Stat") {
            let mut entry = Vec::new();
            field_bytes(&mut entry, 1, b"dir");
            field_bytes(&mut entry, 2, b"/home/cua/dir");
            field_varint(&mut entry, 3, 2);
            let mut response = Vec::new();
            field_msg(&mut response, 1, &entry);
            return Reply::ok(vec![response]);
        }
        if path.ends_with("/ListDir") {
            counted.fetch_add(1, Ordering::SeqCst);
            let mut response = Vec::new();
            field_bytes(&mut response, 1, b"a");
            field_varint(&mut response, 3, 1);
            let mut out = Vec::new();
            field_msg(&mut out, 1, &response);
            field_bytes(&mut out, 2, b"same-page");
            return Reply::ok(vec![out]);
        }
        Reply::error(12)
    })
    .await;
    let client = super::support::grpc_web::client(&server.url()).await;
    harness.fake.set_client(id, client);
    let response = harness
        .tool_id("fs_list", id, json!({"path": "/home/cua/dir"}))
        .await;
    assert_json(
        &response,
        500,
        &error_body("backend_failed", "The desktop could not do that."),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
