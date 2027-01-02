use pasokon::daemon::SpaceStatus;
use pasokon_core::ErrorCode;
use serde_json::json;

use crate::support::{Harness, TOKEN, mock_calls, mock_with_token};

const CONTROLS_REFUSED: &str =
    "A remote computer cannot be paused, stopped, restarted or reset from here.";
const LOGS_REFUSED: &str = "A remote computer has no logs here.";
const EXTERNAL_REFUSED: &str = "The browser view only works for computers on this Mac.";

#[tokio::test]
async fn pause_stop_restart_reset_logs_and_external_are_refused() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;
    let before = mock_calls(&mock);

    for error in [
        h.hub.pause(id, true).await.err(),
        h.hub.pause(id, false).await.err(),
        h.hub.stop(id).await.err(),
        h.hub.restart(id).await.err(),
        h.hub.reset(id).await.err(),
    ] {
        let error = error.expect("refused");
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(error.message, CONTROLS_REFUSED);
    }
    let error = h.hub.logs(id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, LOGS_REFUSED);

    for op in ["suspend", "stop", "restart", "reset"] {
        let response = h
            .op(
                "POST",
                &format!("/v1/operator/spaces/{id}/run"),
                &json!({"op": op}).to_string(),
            )
            .await;
        assert_eq!(response.status, 400, "{op}: {}", response.text());
        let body = response.json();
        assert_eq!(body["error"]["code"], "invalid_input", "{op}");
        assert_eq!(body["error"]["message"], CONTROLS_REFUSED, "{op}");
    }
    let logs = h
        .op("GET", &format!("/v1/operator/spaces/{id}/logs"), "")
        .await;
    assert_eq!(logs.status, 400, "body: {}", logs.text());
    assert_eq!(logs.json()["error"]["code"], "invalid_input");
    assert_eq!(logs.json()["error"]["message"], LOGS_REFUSED);
    let external = h
        .op("POST", &format!("/v1/operator/spaces/{id}/external"), "{}")
        .await;
    assert_eq!(external.status, 400, "body: {}", external.text());
    assert_eq!(external.json()["error"]["code"], "invalid_input");
    assert_eq!(external.json()["error"]["message"], EXTERNAL_REFUSED);

    assert_eq!(mock_calls(&mock), before);
    let view = h.view(id);
    assert_eq!(view.status, SpaceStatus::Running);
    assert_eq!(
        view.lease.owner,
        pasokon_core::Owner::Agent,
        "taking or handing back control was not part of a refusal"
    );
    let state = h.saved_state().expect("state saved");
    assert!(!state.spaces.get(&id).expect("record").paused_by_person);
}
