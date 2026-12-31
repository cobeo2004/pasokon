use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use pasokon_core::SpaceId;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::harness::{self, Harness};
use super::support::{Env, Wire, child_pids, children, code};

async fn desk() -> (Harness, SpaceId, Env) {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    (harness, id, env)
}

fn report(response: &Value) -> Value {
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("report text");
    serde_json::from_str(text).expect("report JSON")
}

async fn collect(wire: &mut Wire, ids: &[i64], timeout: Duration) -> HashMap<i64, Value> {
    let deadline = Instant::now() + timeout;
    let mut found = HashMap::new();
    while found.len() < ids.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let message = wire
            .read_message(remaining)
            .await
            .unwrap_or_else(|| panic!("missing {} responses", ids.len() - found.len()));
        if let Some(id) = message["id"].as_i64()
            && ids.contains(&id)
        {
            found.insert(id, message);
        }
    }
    found
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_execute_calls_at_once_both_answer() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let first = wire.next_id();
    let second = wire.next_id();
    let mut sent_first = first;
    let mut sent_second = second;
    wire.send_tool_call(
        &mut sent_first,
        "execute",
        json!({"script": "await sleep(150); return 'one';", "timeoutSeconds": 10}),
    )
    .await;
    wire.send_tool_call(
        &mut sent_second,
        "execute",
        json!({"script": "await sleep(150); return 'two';", "timeoutSeconds": 10}),
    )
    .await;
    let answers = collect(&mut wire, &[first, second], Duration::from_secs(10)).await;
    assert_eq!(report(&answers[&first])["result"], json!("one"));
    assert_eq!(report(&answers[&second])["result"], json!("two"));
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn five_execute_calls_never_run_more_than_four_at_once() {
    let (_harness, id, env) = desk().await;
    let space = id.to_string();
    let mut wire = code(&env, Some(&space)).await;
    let server_pid = wire.pid();
    let stop = CancellationToken::new();
    let max = Arc::new(AtomicUsize::new(0));
    let sampling = tokio::spawn({
        let stop = stop.clone();
        let max = Arc::clone(&max);
        async move {
            loop {
                let count = child_pids(server_pid).len();
                max.fetch_max(count, Ordering::SeqCst);
                if stop.is_cancelled() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    });
    let mut ids = Vec::new();
    for _ in 0..5 {
        let mut id = wire.next_id();
        ids.push(id);
        wire.send_tool_call(
            &mut id,
            "execute",
            json!({"script": "await sleep(1500); return 'ok';", "timeoutSeconds": 20}),
        )
        .await;
    }
    let answers = collect(&mut wire, &ids, Duration::from_secs(15)).await;
    stop.cancel();
    let _ = sampling.await;
    for id in &ids {
        let value = report(&answers[id]);
        assert_eq!(value["ok"], json!(true), "{value}");
        assert_eq!(value["result"], json!("ok"), "{value}");
    }
    assert!(
        max.load(Ordering::SeqCst) <= 4,
        "more than 4 ran: {}",
        max.load(Ordering::SeqCst)
    );
    assert_eq!(
        max.load(Ordering::SeqCst),
        4,
        "calls did not run four at a time"
    );
    assert!(children(server_pid).is_empty());
    wire.close_stdin().await;
    let _ = wire.wait_exit(Duration::from_secs(3)).await;
}
