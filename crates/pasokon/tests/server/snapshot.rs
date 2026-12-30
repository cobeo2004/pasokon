use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::http;
use super::snapshot_fixture::{build, space};

#[tokio::test]
async fn snapshot_shows_every_status_and_all_three_lease_forms() {
    let fixture = build().await;
    let harness = &fixture.harness;
    let snapshot = harness.hub.snapshot();
    let id_named = |name: &str| -> SpaceId {
        snapshot
            .spaces
            .iter()
            .find(|space| space.name == name)
            .map(|space| space.id)
            .expect("fixture space")
    };

    let agent_lease = json!({
        "owner": "agent",
        "epoch": 1,
        "agent": {"label": "Agent A", "lastActionAt": 1_000_000u64}
    });
    let plain_agent_lease = json!({"owner": "agent", "epoch": 1, "agent": null});

    let mut expected_spaces = vec![
        (
            id_named("Agent Call").to_string(),
            space(
                id_named("Agent Call"),
                "Agent Call",
                json!({"kind": "running"}),
                agent_lease,
            ),
        ),
        (
            id_named("Requested").to_string(),
            space(
                id_named("Requested"),
                "Requested",
                json!({"kind": "running"}),
                json!({
                    "owner": "agent_requested_human",
                    "epoch": 2,
                    "agent": {"label": "Agent B"},
                    "reason": "Need help",
                    "requestedAt": 1_000_000u64,
                    "expiresAt": 1_060_000u64
                }),
            ),
        ),
        (
            id_named("Human Request").to_string(),
            space(
                id_named("Human Request"),
                "Human Request",
                json!({"kind": "running"}),
                json!({
                    "owner": "human",
                    "epoch": 3,
                    "since": 1_000_000u64,
                    "request": {
                        "agentLabel": "Agent C",
                        "reason": "Please look",
                        "waiting": true
                    }
                }),
            ),
        ),
        (
            id_named("Human Null").to_string(),
            space(
                id_named("Human Null"),
                "Human Null",
                json!({"kind": "running"}),
                json!({
                    "owner": "human",
                    "epoch": 2,
                    "since": 1_000_000u64,
                    "request": null
                }),
            ),
        ),
        (
            id_named("Paused Idle").to_string(),
            space(
                id_named("Paused Idle"),
                "Paused Idle",
                json!({"kind": "suspended", "why": "idle"}),
                plain_agent_lease.clone(),
            ),
        ),
        (
            id_named("Paused Person").to_string(),
            space(
                id_named("Paused Person"),
                "Paused Person",
                json!({"kind": "suspended", "why": "person"}),
                plain_agent_lease.clone(),
            ),
        ),
        (
            id_named("Stopped").to_string(),
            space(
                id_named("Stopped"),
                "Stopped",
                json!({"kind": "stopped"}),
                plain_agent_lease.clone(),
            ),
        ),
        (
            id_named("Failed").to_string(),
            space(
                id_named("Failed"),
                "Failed",
                json!({
                    "kind": "failed",
                    "message": "This desktop is missing. Reset or delete it."
                }),
                plain_agent_lease.clone(),
            ),
        ),
        (
            id_named("Busy").to_string(),
            space(
                id_named("Busy"),
                "Busy",
                json!({
                    "kind": "busy",
                    "op": "create",
                    "detail": {"phase": "creating", "fraction": 0.6}
                }),
                plain_agent_lease,
            ),
        ),
    ];
    expected_spaces.sort_by(|left, right| left.0.cmp(&right.0));
    let spaces: Vec<Value> = expected_spaces
        .into_iter()
        .map(|(_, value)| value)
        .collect();

    let version = harness.hub.version();
    let orphan_name = SpaceId::from_bytes([0x33; 8]).container_name();
    let response = http::request(
        harness.port(),
        "GET",
        "/v1/operator/snapshot",
        &harness.op_headers(),
        b"",
    )
    .await;
    let expected = json!({
        "version": version,
        "snapshot": {
            "spaces": spaces,
            "orphans": [{
                "runtimeId": "rt-orphan",
                "name": orphan_name,
                "power": "running",
                "createdAt": 1_234_567u64
            }],
            "running": 4,
            "maxRunning": 5,
            "backendError": null,
            "stateSetAside": false
        }
    });
    super::support::assert_json(&response, 200, &expected);
}
