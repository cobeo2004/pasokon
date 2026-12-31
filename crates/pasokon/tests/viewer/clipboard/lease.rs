use pasokon_core::{AgentRef, Private, SpaceId};
use serde_json::json;

use super::support::{self, ClipboardHarness, assert_error, quoted};

fn marker_scripts(h: &ClipboardHarness, prefix: &str) {
    let read_marker = h.path(&format!("{prefix}-read-started"));
    let write_marker = h.path(&format!("{prefix}-write-started"));
    let dest = h.path(&format!("{prefix}-dest"));
    h.set_read_script(&format!(": > {}\nprintf 'mac text'", quoted(&read_marker)));
    h.set_write_script(&format!(
        ": > {}\n/bin/cat > {}",
        quoted(&write_marker),
        quoted(&dest)
    ));
}

async fn stale_both_ways(h: &ClipboardHarness, id: SpaceId, prefix: &str) {
    marker_scripts(h, prefix);
    for response in [h.send(id).await, h.fetch(id).await] {
        assert_error(&response, 409, "stale_lease", "The lease has changed.");
    }
    assert!(!h.path(&format!("{prefix}-read-started")).exists());
    assert!(!h.path(&format!("{prefix}-write-started")).exists());
    assert_eq!(h.front.state.clipboard_sets().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_holding_control_gets_stale_lease_and_no_tool_runs() {
    let h = support::start().await;
    let id = h.create_space("Desk").await;
    stale_both_ways(&h, id, "agent").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_person_asked_for_gets_stale_lease_and_no_tool_runs() {
    let h = support::start().await;
    let id = h.create_space("Desk").await;
    h.hub
        .request_human(
            id,
            AgentRef {
                id: "agent-a".to_string(),
                label: "Agent A".to_string(),
            },
            Private::new("Please help."),
            60_000,
        )
        .expect("request human");
    stale_both_ways(&h, id, "asked").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_person_holding_another_computer_gets_stale_lease_and_no_tool_runs() {
    let h = support::start().await;
    let first = h.create_space("First").await;
    let second = h.create_space("Second").await;
    h.take(second).await;
    stale_both_ways(&h, first, "another").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paused_space_is_not_running() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    h.hub
        .pause(id, true)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    marker_scripts(&h, "paused");
    for response in [h.send(id).await, h.fetch(id).await] {
        assert_error(
            &response,
            409,
            "space_not_running",
            "The space is not running.",
        );
    }
    assert!(!h.path("paused-read-started").exists());
    assert!(!h.path("paused-write-started").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_agent_token_gets_unauthorized_or_not_found_on_both_routes() {
    let h = support::start().await;
    let id = h.create_space("Desk").await;
    let agent = h.agent_headers();
    for op in ["send", "fetch"] {
        let target = format!("/v1/operator/spaces/{id}/clipboard/{op}");
        let response = h.request("POST", &target, &agent, "{}").await;
        assert_error(&response, 401, "unauthorized", "Unauthorized.");
        let target = format!("/v1/agent/spaces/{id}/clipboard/{op}");
        let response = h.request("POST", &target, &agent, "{}").await;
        assert_eq!(response.status, 404, "body: {}", response.text());
        assert_eq!(response.json(), json!({}));
    }
}
