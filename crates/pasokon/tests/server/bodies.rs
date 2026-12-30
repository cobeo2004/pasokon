use super::http;
use super::support::{assert_json, error_body};

#[tokio::test]
async fn broken_json_is_invalid_input_without_echoing_text() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let secret = "SECRETWORD-IN-BROKEN-BODY";
    let broken = format!(r#"{{"name":"{secret}","#);
    let response = harness
        .request("POST", "/v1/operator/spaces", &headers, &broken)
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "The request is not valid."),
    );
    assert!(!response.text().contains(secret));
    assert!(!response.text().contains("EOF"));
    assert!(!response.text().contains("line"));
}

#[tokio::test]
async fn unknown_fields_and_wrong_types_are_invalid_input() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    for (method, target, body) in [
        (
            "POST",
            "/v1/operator/spaces",
            r#"{"name":"Desk","workspace":null,"bogus":1}"#,
        ),
        (
            "POST",
            "/v1/operator/spaces",
            r#"{"name":5,"workspace":null}"#,
        ),
        ("POST", "/v1/operator/spaces", r#"{"name":"Desk"}"#),
        (
            "POST",
            "/v1/operator/spaces/0000000000000000/run",
            r#"{"op":"bogus"}"#,
        ),
        (
            "POST",
            "/v1/operator/spaces/0000000000000000/run",
            r#"{"op":"start","extra":1}"#,
        ),
        (
            "POST",
            "/v1/operator/spaces/0000000000000000/hand-back",
            r#"{"epoch":1,"note":4}"#,
        ),
        ("GET", "/v1/operator/snapshot?after=1&unknown=2", ""),
    ] {
        let response = harness.request(method, target, &headers, body).await;
        assert_json(
            &response,
            400,
            &error_body("invalid_input", "The request is not valid."),
        );
    }
}

#[tokio::test]
async fn bodies_over_256_kib_are_too_large() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let mut body = vec![b' '; 257 * 1024];
    body.push(b'x');
    let response = http::request(
        harness.port(),
        "PUT",
        "/v1/operator/settings",
        &headers,
        &body,
    )
    .await;
    assert_json(
        &response,
        413,
        &error_body("file_too_large", "The request is too large."),
    );
}

#[tokio::test]
async fn a_note_of_2001_characters_is_refused() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let note = "n".repeat(2001);
    let body = serde_json::json!({"epoch": 1, "note": note}).to_string();
    let response = harness
        .request(
            "POST",
            "/v1/operator/spaces/0000000000000000/hand-back",
            &headers,
            &body,
        )
        .await;
    assert_json(
        &response,
        400,
        &error_body("invalid_input", "Note must be at most 2000 characters."),
    );
}

#[tokio::test]
async fn a_note_of_2000_characters_parses() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let note = "n".repeat(2000);
    let body = serde_json::json!({"epoch": 1, "note": note}).to_string();
    let response = harness
        .request(
            "POST",
            "/v1/operator/spaces/0000000000000000/hand-back",
            &headers,
            &body,
        )
        .await;
    assert_json(
        &response,
        404,
        &error_body("space_not_found", "Space not found."),
    );
}

#[tokio::test]
async fn empty_body_and_bad_queries_are_invalid_input() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    for (method, target) in [
        ("POST", "/v1/operator/spaces"),
        ("POST", "/v1/operator/spaces/0000000000000000/take"),
        ("GET", "/v1/operator/snapshot?waitMs=30001"),
        ("GET", "/v1/operator/snapshot?after=abc"),
        ("GET", "/v1/operator/snapshot?after=-1"),
        ("GET", "/v1/operator/snapshot?waitMs=1&waitMs=2"),
    ] {
        let response = harness.request(method, target, &headers, "").await;
        assert_json(
            &response,
            400,
            &error_body("invalid_input", "The request is not valid."),
        );
    }
}
