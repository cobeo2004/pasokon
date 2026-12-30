use std::time::Duration;

use pasokon_core::{AgentRef, CallKind, CoreError, ErrorCode, Guest, Limits, Owner, Private};

use super::support::{assert_json, error_body, make_space, wait_for};

fn assert_closing(error: CoreError) {
    assert_eq!(error.code, ErrorCode::DaemonNotRunning);
    assert_eq!(error.message, "pasokon is closing.");
}

#[tokio::test]
async fn close_cancels_held_creates_refuses_new_work_and_allows_hand_back() {
    let (harness, fake) = super::support::start_fake().await;
    let hand = make_space(&harness, "Hand").await;
    harness.hub.take(hand).await.expect("take");

    let hold = fake.hold_create();
    let (held, held_handle) = harness
        .hub
        .create("Held", Guest::Linux, None)
        .await
        .expect("create starts");
    wait_for(
        || async {
            harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == held)
                .and_then(|space| match space.status {
                    pasokon::daemon::SpaceStatus::Busy {
                        detail: Some(_), ..
                    } => Some(()),
                    _ => None,
                })
        },
        Duration::from_secs(5),
    )
    .await;

    let closer = {
        let hub = harness.hub.clone();
        tokio::spawn(async move {
            hub.close(Duration::from_secs(5)).await;
        })
    };
    let defaults = Limits {
        max_running: 5,
        ..Limits::default()
    };
    loop {
        match harness.hub.set_limits(defaults) {
            Err(error) if error.code == ErrorCode::DaemonNotRunning => break,
            _ => tokio::task::yield_now().await,
        }
    }

    let refused_rpc = harness
        .op(
            "POST",
            "/v1/operator/spaces",
            r#"{"name":"Refused","workspace":null}"#,
        )
        .await;
    assert_json(
        &refused_rpc,
        409,
        &error_body("daemon_not_running", "pasokon is closing."),
    );

    assert_closing(
        harness
            .hub
            .create("Refused", Guest::Linux, None)
            .await
            .map(|_| ())
            .expect_err("create refused"),
    );
    assert_closing(
        harness
            .hub
            .start(hand)
            .await
            .map(|_| ())
            .expect_err("start refused"),
    );
    assert_closing(
        harness
            .hub
            .take(hand)
            .await
            .map(|_| ())
            .expect_err("take refused"),
    );
    assert_closing(
        harness
            .hub
            .request_human(
                hand,
                AgentRef {
                    id: "a".to_string(),
                    label: "Agent".to_string(),
                },
                Private::new("reason"),
                60_000,
            )
            .map(|_| ())
            .expect_err("request refused"),
    );
    assert_closing(
        harness
            .hub
            .run_call(
                hand,
                AgentRef {
                    id: "a".to_string(),
                    label: "Agent".to_string(),
                },
                CallKind::Read,
                |_context| async { Ok(()) },
            )
            .await
            .map(|_| ())
            .expect_err("call refused"),
    );

    let handed = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{hand}/hand-back"),
            r#"{"epoch":2,"note":""}"#,
        )
        .await;
    assert_json(
        &handed,
        200,
        &serde_json::json!({"lease": {"owner": "agent", "epoch": 3, "agent": null}}),
    );
    let view = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == hand)
        .expect("hand space");
    assert_eq!(view.lease.owner, Owner::Agent);
    assert_eq!(view.lease.epoch, 3);

    tokio::time::timeout(Duration::from_secs(5), closer)
        .await
        .expect("close finishes")
        .expect("close task");
    assert!(
        harness
            .hub
            .snapshot()
            .spaces
            .iter()
            .all(|space| space.id != held),
        "held create is removed"
    );
    let result = held_handle.wait().await;
    assert!(result.is_err(), "held create fails");
    harness.hub.close(Duration::from_millis(100)).await;
    drop(hold);
}

#[tokio::test]
async fn close_cancels_a_running_agent_call_with_daemon_not_running() {
    let (harness, _fake) = super::support::start_fake().await;
    let id = make_space(&harness, "Call").await;
    let call = {
        let hub = harness.hub.clone();
        tokio::spawn(async move {
            hub.run_call::<(), _, _>(
                id,
                AgentRef {
                    id: "a1".to_string(),
                    label: "Agent A".to_string(),
                },
                CallKind::Read,
                |context| async move {
                    context.cancelled.cancelled().await;
                    Err(CoreError::new(ErrorCode::BackendFailed, "stopped"))
                },
            )
            .await
        })
    };
    wait_for(
        || async {
            let space = harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == id)?;
            space.lease.last_agent.is_some().then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    harness.hub.close(Duration::from_secs(2)).await;
    let result = tokio::time::timeout(Duration::from_secs(2), call)
        .await
        .expect("call ends")
        .expect("call task");
    assert_closing(result.map(|_| ()).expect_err("call cancelled"));
}
