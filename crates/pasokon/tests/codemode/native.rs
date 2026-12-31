//! Built-ins that never ask for the stop, and memory outside the script's heap.
use std::time::{Duration, Instant};

use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::support::{desk, report_json, run_task, wait_report};

const STUCK: &str = "const a = []; a.length = 2 ** 32 - 1; for (;;) a.reverse();";
/// 300 KB in the heap, but 700,000 objects once written out.
const ROWS: &str = "const row = []; for (let i = 0; i < 1000; i++) row.push({ a: 0 });\nconst rows = []; for (let i = 0; i < 700; i++) rows.push(row);\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_builtin_that_never_ends_still_times_out() {
    let desk = desk().await;
    for script in [
        STUCK,
        "Array.prototype.shift.call({ length: 2 ** 53 - 1 });",
        "const a = []; a.length = 2 ** 32 - 1; return a.join('').length;",
        "return 'a'.repeat(8000000).indexOf('a'.repeat(4000000) + 'b');",
    ] {
        let started = Instant::now();
        let value = wait_report(run_task(
            desk.client(),
            format!("console.log('kept');\n{script}"),
            1,
            CancellationToken::new(),
        ))
        .await;
        assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
        assert_eq!(value["logs"], json!(["kept"]), "{value}");
        assert!(started.elapsed() < Duration::from_secs(4), "{script}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_ends_a_builtin_that_never_ends() {
    let desk = desk().await;
    let cancel = CancellationToken::new();
    let handle = run_task(desk.client(), STUCK.to_string(), 60, cancel.clone());
    tokio::time::sleep(Duration::from_millis(500)).await;
    cancel.cancel();
    let value = wait_report(handle).await;
    assert_eq!(value["error"]["code"], json!("cancelled"), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waiting_for_a_person_longer_than_the_timeout_is_not_overdue() {
    let desk = desk().await;
    let handle = run_task(
        desk.client(),
        "try { await pasokon.requestHumanTakeover({ reason: 'help' }); } catch (e) {}\nreturn 1;"
            .to_string(),
        1,
        CancellationToken::new(),
    );
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(!handle.is_finished());
    handle.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn arguments_and_pictures_with_too_many_values_are_refused() {
    let desk = desk().await;
    let value = desk
        .json(
            &format!("{ROWS}const out = [];\nfor (const call of [pasokon.click, pasokon.attachImage]) {{ try {{ await call({{ rows }}); }} catch (e) {{ out.push(e.code); }} }}\nreturn out;"),
            20,
        )
        .await;
    assert_eq!(
        value["result"],
        json!(["invalid_input", "invalid_input"]),
        "{value}"
    );
    assert_eq!(value["callsMade"], json!(0), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_result_with_too_many_values_is_cut_to_text() {
    let desk = desk().await;
    let report = desk.eval(&format!("{ROWS}return rows;"), 20).await;
    let value = report_json(report);
    assert_eq!(value["ok"], json!(true));
    assert_eq!(value["truncated"], json!(true));
    let text = value["result"].as_str().expect("cut text");
    assert!(text.starts_with(r#"[[{"a":0},{"a":0}"#));
    assert!(value["result"].to_string().len() <= 64 * 1024);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn half_an_emoji_ends_no_script() {
    let desk = desk().await;
    let value = desk
        .json(
            "const cut = 'hi 😀'.slice(0, 4);\nconsole.log(cut);\nawait pasokon.typeText({ text: cut });\nreturn { cut, same: '\\\\ud83d 😀' };",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(
        value["result"],
        json!({"cut": "hi \u{fffd}", "same": "\\ud83d 😀"})
    );
    assert_eq!(value["callsMade"], json!(1), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_memory_after_an_await_or_for_an_answer_is_script_oom() {
    let desk = desk().await;
    for script in [
        "await pasokon.spaceInfo();\nconst a = []; for (;;) a.push(new Uint8Array(100000));",
        "const path = '/tmp/big.txt';\nawait pasokon.fsWrite({ path, content: 'x'.repeat(900000) });\nconst keep = []; for (let i = 0; i < 290; i++) keep.push(new Uint8Array(100000));\nawait pasokon.fsRead({ path });\nreturn keep.length;",
    ] {
        let started = Instant::now();
        let value = desk.json(script, 5).await;
        assert_eq!(value["error"]["code"], json!("script_oom"), "{value}");
        assert!(started.elapsed() < Duration::from_secs(3), "{script}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_said_after_a_stop_is_in_the_report() {
    let desk = desk().await;
    let value = desk
        .json(
            "for (let i = 0; i < 51; i++) pasokon.getScreenSize();\nconsole.log('after');\nawait pasokon.attachImage({ image: '/9j/', mimeType: 'image/jpeg', width: 1, height: 1 });",
            5,
        )
        .await;
    assert_eq!(
        value["error"]["code"],
        json!("tool_call_limit_exceeded"),
        "{value}"
    );
    assert_eq!(value["logs"], json!([]), "{value}");
    assert_eq!(value["images"], json!([]), "{value}");
}
