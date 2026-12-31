use std::time::{Duration, Instant};

use serde_json::json;

use super::super::prepared::{
    Prepared, Reply, error_response, ok_result, request_json, request_line,
};
use super::super::support::{Env, parse_stdout_json, stderr_text};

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
