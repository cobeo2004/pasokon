use serde_json::json;

use super::support::assert_json;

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
