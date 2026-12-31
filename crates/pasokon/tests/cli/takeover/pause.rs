use std::time::Duration;

use serde_json::json;

use super::super::prepared::{Prepared, Reply, ok_result};
use super::super::support::{Env, parse_stdout_json, stderr_text};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_calls_pause_a_second_after_a_quick_answer() {
    let server = Prepared::start(|index, _| match index {
        0 | 1 => Reply::Bytes(ok_result(&json!({
            "state": "waiting",
            "next": "A person has been asked. Call takeover_status again to keep waiting.",
            "expiresAt": 1_900_000
        }))),
        _ => Reply::Bytes(ok_result(&json!({
            "state": "agent_in_control",
            "next": "You have control. Look at the desktop again before you go on.",
            "notes": []
        }))),
    })
    .await;
    let env = Env::new();
    env.write_info(server.port, std::process::id(), "tok");
    let output = env.run(&["request-human-takeover", "why", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(parse_stdout_json(&output)["state"], "agent_in_control");
    let times = server.times();
    assert_eq!(times.len(), 3, "one request and two status calls");
    let gap = times[2].saturating_duration_since(times[1]);
    assert!(
        gap >= Duration::from_millis(900),
        "status calls were {gap:?} apart, not about one second"
    );
}
