use pasokon::backend::SpaceBackend;
use pasokon::backend::SpaceRuntime;
use pasokon_core::{AgentRef, CallKind, Guest, Power, Private, Runtime, SpaceId};
use serde_json::{Value, json};

use super::support::{Harness, make_space, wait_for};

pub struct Fixture {
    pub harness: Harness,
    _hold: pasokon::backend::fake::CreateHoldGuard,
}

pub async fn build() -> Fixture {
    let (harness, fake) = super::support::start_fake().await;
    let agent_call = make_space(&harness, "Agent Call").await;
    harness
        .hub
        .run_call(
            agent_call,
            AgentRef {
                id: "a1".to_string(),
                label: "Agent A".to_string(),
            },
            CallKind::Read,
            |_context| async { Ok(()) },
        )
        .await
        .expect("agent call");

    let requested = make_space(&harness, "Requested").await;
    harness
        .hub
        .request_human(
            requested,
            AgentRef {
                id: "a2".to_string(),
                label: "Agent B".to_string(),
            },
            Private::new("Need help"),
            60_000,
        )
        .expect("request human");

    let human_request = make_space(&harness, "Human Request").await;
    harness
        .hub
        .request_human(
            human_request,
            AgentRef {
                id: "a3".to_string(),
                label: "Agent C".to_string(),
            },
            Private::new("Please look"),
            60_000,
        )
        .expect("request human");
    harness.hub.take(human_request).await.expect("take");

    let human_null = make_space(&harness, "Human Null").await;
    harness.hub.take(human_null).await.expect("take");

    let paused_idle = make_space(&harness, "Paused Idle").await;
    harness
        .hub
        .pause(paused_idle, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");

    let paused_person = make_space(&harness, "Paused Person").await;
    harness
        .hub
        .pause(paused_person, true)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");

    let stopped = make_space(&harness, "Stopped").await;
    harness
        .hub
        .stop(stopped)
        .await
        .expect("stop starts")
        .wait()
        .await
        .expect("stop finishes");

    let failed = make_space(&harness, "Failed").await;
    let _ = fake.delete(failed).await;

    let hold = fake.hold_create();
    let (busy, _handle) = harness
        .hub
        .create("Busy", Guest::Linux, None)
        .await
        .expect("create starts");
    wait_for(
        || async {
            let status = harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == busy)
                .map(|space| space.status);
            match status {
                Some(pasokon::daemon::SpaceStatus::Busy {
                    detail: Some(detail),
                    ..
                }) if detail.fraction == Some(0.6) => Some(()),
                _ => None,
            }
        },
        std::time::Duration::from_secs(5),
    )
    .await;

    let orphan = SpaceId::from_bytes([0x33; 8]);
    fake.add(SpaceRuntime {
        runtime: Runtime {
            runtime_id: "rt-orphan".to_string(),
            name: orphan.container_name(),
            power: Power::Running,
            created_at: Some(1_234_567),
        },
        memory_mb: 2048,
    });
    harness.hub.refresh().await;

    Fixture {
        harness,
        _hold: hold,
    }
}

pub fn space(id: SpaceId, name: &str, status: Value, lease: Value) -> Value {
    json!({
        "id": id.to_string(),
        "name": name,
        "backend": "docker",
        "guest": "linux",
        "workspace": null,
        "removedWorkspace": null,
        "status": status,
        "lease": lease,
        "lastActiveAt": 1_000_000u64,
        "memoryMb": 2048u64,
        "project": {
            "synced": null,
            "manifest": null,
            "job": null,
            "ready": false,
            "server": null,
            "failure": null
        },
        "hostPort": null
    })
}
