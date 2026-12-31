use pasokon::backend::SpaceLogs;
use pasokon::backend::fake::Op;
use pasokon_core::{CoreError, ErrorCode, SpaceId};

use super::support::start_fake;
use super::support::{assert_json, error_body, make_space};

const MARKER: &str = "FAKE_LOG_LINE_MARKER_91c4";
const CHILD_ENV: &str = "PASOKON_LOGS_PRIVACY_CHILD";

fn logs_target(id: SpaceId) -> String {
    format!("/v1/operator/spaces/{id}/logs")
}

#[tokio::test]
async fn logs_success_and_refusals_are_exact() {
    let (harness, fake) = start_fake().await;
    let id = make_space(&harness, "Logs").await;
    fake.set_logs(
        id,
        SpaceLogs {
            lines: vec!["one".to_string(), "two".to_string()],
            truncated: true,
        },
    );
    let response = harness.op("GET", &logs_target(id), "").await;
    assert_json(
        &response,
        200,
        &serde_json::json!({"lines": ["one", "two"], "truncated": true}),
    );

    let missing = harness
        .op("GET", "/v1/operator/spaces/0000000000000000/logs", "")
        .await;
    assert_json(
        &missing,
        404,
        &error_body("space_not_found", "Space not found."),
    );

    fake.fail_next(
        Op::Logs,
        CoreError::new(ErrorCode::BackendFailed, "The operation timed out."),
    );
    let failed = harness.op("GET", &logs_target(id), "").await;
    assert_json(
        &failed,
        500,
        &error_body("backend_failed", "The operation timed out."),
    );

    let agent = harness
        .request("GET", &logs_target(id), &harness.agent_headers(), "")
        .await;
    assert_json(&agent, 401, &error_body("unauthorized", "Unauthorized."));

    let post = harness.op("POST", &logs_target(id), "{}").await;
    assert_json(&post, 404, &serde_json::json!({}));
}

#[tokio::test]
async fn a_marker_line_never_reaches_an_error_or_a_daemon_log_line() {
    if std::env::var_os(CHILD_ENV).is_some() {
        let (harness, fake) = start_fake().await;
        let id = make_space(&harness, "Privacy").await;
        fake.set_logs(
            id,
            SpaceLogs {
                lines: vec![MARKER.to_string()],
                truncated: false,
            },
        );
        let ok = harness.op("GET", &logs_target(id), "").await;
        assert_eq!(ok.status, 200);
        assert_eq!(ok.json()["lines"][0], MARKER);

        fake.fail_next(
            Op::Logs,
            CoreError::new(ErrorCode::BackendFailed, "The operation timed out."),
        );
        let failed = harness.op("GET", &logs_target(id), "").await;
        assert_eq!(failed.status, 500);
        assert!(!failed.text().contains(MARKER));

        let missing = harness
            .op("GET", "/v1/operator/spaces/0000000000000000/logs", "")
            .await;
        assert!(!missing.text().contains(MARKER));

        let post = harness.op("POST", &logs_target(id), "{}").await;
        assert!(!post.text().contains(MARKER));
        return;
    }

    let exe = std::env::current_exe().unwrap();
    let output = std::process::Command::new(exe)
        .arg("--exact")
        .arg("logs::a_marker_line_never_reaches_an_error_or_a_daemon_log_line")
        .arg("--nocapture")
        .env(CHILD_ENV, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "privacy child failed");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains(MARKER),
        "the marker line reached a daemon log line"
    );
}
