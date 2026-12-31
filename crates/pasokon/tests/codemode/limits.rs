use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::support::{CountingProxy, desk};

fn content_bytes(value: &Value) -> (usize, usize) {
    let result = value
        .get("result")
        .map(|result| serde_json::to_string(result).expect("result JSON").len())
        .unwrap_or(0);
    let logs = value
        .get("logs")
        .and_then(Value::as_array)
        .map(|logs| logs.iter().filter_map(Value::as_str).map(str::len).sum())
        .unwrap_or(0);
    (result, logs)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn infinite_loops_and_try_finally_and_regexp_stop_at_the_timeout() {
    let desk = desk().await;
    let started = Instant::now();
    let value = desk.json("console.log('before'); while (true) {}", 1).await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("The script ran out of time."),
        "{value}"
    );
    assert_eq!(value["logs"], json!(["before"]), "{value}");
    assert!(started.elapsed() < Duration::from_secs(3));

    let value = desk
        .json(
            "console.log('before'); try { while (true) {} } catch (e) { console.log('caught'); } finally { console.log('finally'); } return 1;",
            1,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
    assert_eq!(value["logs"], json!(["before"]), "{value}");

    let value = desk
        .json(
            "console.log('start'); /(a+)+$/.test('a'.repeat(30) + 'b'); return 1;",
            1,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
    assert_eq!(value["logs"], json!(["start"]), "{value}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn arrays_strings_and_deep_recursion_stay_within_limits() {
    let desk = desk().await;
    for script in [
        "new Array(1e9).fill(0); return 1;",
        "let a = []; while (true) { a.push('x'.repeat(1024)); }",
        "return 'a'.repeat(40 * 1024 * 1024);",
    ] {
        let value = desk.json(script, 5).await;
        assert_eq!(value["ok"], json!(false), "{value}");
        assert_eq!(value["error"]["code"], json!("script_oom"), "{value}");
        assert!(value["error"]["message"].as_str().is_some());
    }
    let value = desk
        .json("function f(n) { return f(n + 1); } return f(0);", 5)
        .await;
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert!(
        value["error"]["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("RangeError:")),
        "{value}"
    );
    assert_eq!(value["error"]["line"], json!(1), "{value}");

    let value = desk.json("await new Promise(() => {});", 1).await;
    assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_fifty_first_call_is_never_sent() {
    let desk = desk().await;
    let proxy = CountingProxy::start(desk.h.port(), Duration::ZERO).await;
    let value = desk
        .json_at(
            proxy.port,
            "for (let i = 0; i < 51; i++) { await pasokon.getScreenSize(); } return 'done';",
            10,
        )
        .await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(
        value["error"]["code"],
        json!("tool_call_limit_exceeded"),
        "{value}"
    );
    assert_eq!(
        value["error"]["message"],
        json!("A script can make at most 50 calls."),
        "{value}"
    );
    assert_eq!(value["callsMade"], json!(50), "{value}");
    assert_eq!(
        proxy.count_for("/v1/agent/tools/get_screen_size"),
        50,
        "{:?}",
        proxy.paths()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ten_calls_at_once_never_run_more_than_four_at_a_time() {
    let desk = desk().await;
    let proxy = CountingProxy::start(desk.h.port(), Duration::from_millis(100)).await;
    let value = desk
        .json_at(
            proxy.port,
            "const calls = []; for (let i = 0; i < 10; i++) calls.push(pasokon.getScreenSize()); await Promise.all(calls); return 'ok';",
            10,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!("ok"), "{value}");
    assert_eq!(value["callsMade"], json!(10), "{value}");
    assert!(
        proxy.max_active() <= 4,
        "max active was {}",
        proxy.max_active()
    );
    assert_eq!(proxy.max_active(), 4, "calls never ran concurrently");
    assert_eq!(proxy.count_for("/v1/agent/tools/get_screen_size"), 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn logs_and_result_caps_cut_on_character_borders() {
    let desk = desk().await;
    let value = desk
        .json(
            "for (let i = 0; i < 4000; i++) console.log('😀'.repeat(5) + i); return 'ok';",
            10,
        )
        .await;
    let (result_len, logs_len) = content_bytes(&value);
    assert_eq!(value["result"], json!("ok"), "{value}");
    assert_eq!(value["truncated"], json!(true), "{value}");
    assert!(logs_len <= 64 * 1024);
    assert!(result_len + logs_len <= 64 * 1024);
    assert!(logs_len > 60 * 1024, "logs stopped early at {logs_len}");
    assert!(
        value["logs"]
            .as_array()
            .is_some_and(|logs| logs.len() > 100)
    );

    let value = desk.json("return '😀'.repeat(20000);", 10).await;
    let (result_len, logs_len) = content_bytes(&value);
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["truncated"], json!(true), "{value}");
    assert!(value["result"].is_string(), "{value}");
    let result = value["result"].as_str().expect("string result");
    assert!(
        result.starts_with('"') && result.contains('😀'),
        "{result:.20}"
    );
    assert!(result_len + logs_len <= 64 * 1024);
    assert!(
        result_len >= 48 * 1024,
        "result was cut too short: {result_len}"
    );

    let value = desk
        .json(
            "for (let i = 0; i < 4000; i++) console.log('😀'.repeat(5) + i); return '😀'.repeat(20000);",
            10,
        )
        .await;
    let (result_len, logs_len) = content_bytes(&value);
    assert_eq!(value["truncated"], json!(true), "{value}");
    assert!(value["result"].is_string(), "{value}");
    assert!(result_len + logs_len <= 64 * 1024);
    assert!(
        logs_len >= 16 * 1024 - 4,
        "logs lost their 16 KiB: {logs_len}"
    );
    assert!(
        result_len >= 48 * 1024,
        "result was cut too short: {result_len}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn script_size_timeout_sleep_and_empty_inputs_are_checked_first() {
    let desk = desk().await;
    let proxy = CountingProxy::start(desk.h.port(), Duration::ZERO).await;
    let exact = format!("return 1;{}", " ".repeat(64 * 1024 - 9));
    assert_eq!(exact.len(), 64 * 1024);
    let value = desk.json_at(proxy.port, &exact, 5).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!(1), "{value}");

    let proxy = CountingProxy::start(desk.h.port(), Duration::ZERO).await;
    let too_big = format!("return 1;{}", " ".repeat(64 * 1024 - 8));
    let value = desk.json_at(proxy.port, &too_big, 5).await;
    assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
    assert!(proxy.paths().is_empty(), "too big script contacted daemon");

    let proxy = CountingProxy::start(desk.h.port(), Duration::ZERO).await;
    let value = desk.json_at(proxy.port, "", 5).await;
    assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
    assert!(proxy.paths().is_empty(), "empty script contacted daemon");

    let client = desk.client_at(proxy.port);
    for seconds in [0, 301] {
        let report = pasokon::codemode::run(
            &client,
            "return 1;".to_string(),
            Duration::from_secs(seconds),
            tokio_util::sync::CancellationToken::new(),
        )
        .await;
        let value = serde_json::to_value(&report).expect("report");
        assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
    }
    assert!(proxy.paths().is_empty(), "bad timeout contacted daemon");

    let value = desk
        .json(
            "const codes = [];\nfor (const ms of [-1, 300001, '1']) { try { await sleep(ms); } catch (e) { codes.push(e.code); } }\nawait sleep(0);\nreturn codes;",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(
        value["result"],
        json!(["invalid_input", "invalid_input", "invalid_input"]),
        "{value}"
    );
}
