use std::process::Child;
use std::time::{Duration, Instant};

use pasokon_core::Owner;
use serde_json::json;

use super::harness;
use super::prepared::{Prepared, Reply, error_response, ok_result, request_json, request_line};
use super::proxy::RecordingProxy;
use super::support::{Env, parse_stdout_json, stderr_text};
use super::wait::wait_until;

async fn wait_output(child: Child) -> std::process::Output {
    let handle =
        tokio::task::spawn_blocking(move || child.wait_with_output().expect("wait pasokon"));
    tokio::time::timeout(Duration::from_secs(15), handle)
        .await
        .expect("pasokon did not finish in time")
        .expect("join wait")
}

async fn owner_is(harness: &harness::Harness, id: pasokon_core::SpaceId, owner: Owner) -> bool {
    harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .is_some_and(|view| view.lease.owner == owner)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_once_stops_after_the_first_answer() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = RecordingProxy::start(harness.port()).await;
    let env = Env::new();
    env.write_info(proxy.port, std::process::id(), harness.server.agent_token());
    let space = id.to_string();
    let child = env.spawn(
        &[
            "request-human-takeover",
            "--once",
            "--timeout-seconds",
            "30",
            "need a person",
            "--space",
            &space,
            "--json",
        ],
        &[],
    );
    wait_until(
        || async {
            owner_is(&harness, id, Owner::AgentRequestedHuman)
                .await
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "{}", take.text());
    let output = wait_output(child).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr_text(&output));
    assert_eq!(
        parse_stdout_json(&output),
        json!({
            "state": "human_in_control",
            "next": "A person is in control. Call takeover_status again to wait until they hand back."
        })
    );
    assert_eq!(stderr_text(&output), "Waiting for a person.\n");
    let requests = proxy.requests();
    assert_eq!(requests.len(), 1, "--once must not ask for status");
    assert_eq!(
        request_line(&requests[0]),
        "POST /v1/agent/tools/request_human_takeover HTTP/1.1"
    );
    assert_eq!(
        request_json(&requests[0])["args"],
        json!({"reason": "need a person", "timeoutSeconds": 30})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_waits_for_the_note_and_sends_the_request_once() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let proxy = RecordingProxy::start(harness.port()).await;
    let env = Env::new();
    env.write_info(proxy.port, std::process::id(), harness.server.agent_token());
    let space = id.to_string();
    let child = env.spawn(
        &[
            "request-human-takeover",
            "need help",
            "--space",
            &space,
            "--json",
        ],
        &[],
    );
    wait_until(
        || async {
            owner_is(&harness, id, Owner::AgentRequestedHuman)
                .await
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let take = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(take.status, 200, "{}", take.text());
    wait_until(
        || async { (proxy.count() >= 2).then_some(()) },
        Duration::from_secs(5),
    )
    .await;
    let epoch = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("space")
        .lease
        .epoch;
    let hand_back = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            &json!({"epoch": epoch, "note": "note for agent"}).to_string(),
        )
        .await;
    assert_eq!(hand_back.status, 200, "{}", hand_back.text());
    let output = wait_output(child).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr_text(&output));
    let value = parse_stdout_json(&output);
    assert_eq!(value["state"], "agent_in_control");
    assert_eq!(value["notes"], json!(["note for agent"]));
    assert_eq!(stderr_text(&output), "Waiting for a person.\n");
    let requests = proxy.requests();
    let request_count = requests
        .iter()
        .filter(|request| request_line(request).contains("/request_human_takeover "))
        .count();
    assert_eq!(request_count, 1, "the request must be sent once");
    assert!(
        requests
            .iter()
            .any(|request| request_line(request).contains("/takeover_status "))
    );
    let status = requests
        .iter()
        .find(|request| request_line(request).contains("/takeover_status "))
        .expect("status request");
    assert_eq!(
        request_json(status)["args"],
        json!({"waitSeconds": 45}),
        "the loop waits 45 seconds per status call"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn takeover_loop_stops_on_the_timeout_error() {
    let server = Prepared::start(|index, _| {
        if index == 0 {
            Reply::Bytes(ok_result(&json!({
                "state": "waiting",
                "next": "A person has been asked. Call takeover_status again to keep waiting.",
                "expiresAt": 1_900_000
            })))
        } else {
            Reply::Bytes(error_response(
                409,
                "takeover_timeout",
                "Nobody answered in time. Do not ask again. Try your work again later.",
            ))
        }
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let output = env.run(
        &["request-human-takeover", "need help", "--json"],
        &[],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        parse_stdout_json(&output),
        json!({
            "error": {
                "code": "takeover_timeout",
                "message": "Nobody answered in time. Do not ask again. Try your work again later."
            }
        })
    );
    assert_eq!(stderr_text(&output), "Waiting for a person.\n");
    assert_eq!(server.count(), 2);
    let requests = server.requests();
    assert_eq!(
        request_line(&requests[0]),
        "POST /v1/agent/tools/request_human_takeover HTTP/1.1"
    );
    assert_eq!(
        request_line(&requests[1]),
        "POST /v1/agent/tools/takeover_status HTTP/1.1"
    );
    assert_eq!(
        request_json(&requests[1])["args"],
        json!({"waitSeconds": 45})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_status_call_cut_after_sending_is_asked_again_at_most_three_times() {
    let server = Prepared::start(|_, _| Reply::Cut).await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let started = Instant::now();
    let output = env.run(&["takeover-status", "--wait-seconds", "0"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr_text(&output),
        "pasokon: The service stopped before it answered. The action may have happened. (backend_failed)\n"
    );
    assert_eq!(server.count(), 4, "the first ask and three re-asks");
    assert!(started.elapsed() >= Duration::from_millis(2_800));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cut_status_call_can_succeed_on_the_next_ask() {
    let server = Prepared::start(|index, _| {
        if index == 0 {
            Reply::Cut
        } else {
            Reply::Bytes(ok_result(&json!({
                "state": "agent_in_control",
                "next": "You have control. Look at the desktop again before you go on.",
                "notes": []
            })))
        }
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let started = Instant::now();
    let output = env.run(
        &["takeover-status", "--wait-seconds", "0", "--json"],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(server.count(), 2);
    assert_eq!(
        parse_stdout_json(&output),
        json!({
            "state": "agent_in_control",
            "next": "You have control. Look at the desktop again before you go on.",
            "notes": []
        })
    );
    assert!(started.elapsed() >= Duration::from_millis(900));
}
