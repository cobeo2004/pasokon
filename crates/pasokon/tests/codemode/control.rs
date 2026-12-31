use std::time::{Duration, Instant};

use pasokon::codemode;
use pasokon_core::{Owner, Private};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::support::{Desk, desk};
use super::wait::wait_until;

async fn take_op(desk: &Desk) {
    let response = desk
        .h
        .op(
            "POST",
            &format!("/v1/operator/spaces/{}/take", desk.id),
            "{}",
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
}

async fn hand_back_op(desk: &Desk, note: &str) {
    let epoch = desk
        .h
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == desk.id)
        .expect("space")
        .lease
        .epoch;
    let body = json!({"epoch": epoch, "note": note}).to_string();
    let response = desk
        .h
        .op(
            "POST",
            &format!("/v1/operator/spaces/{}/hand-back", desk.id),
            &body,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
}

async fn wait_owner(desk: &Desk, owner: Owner) {
    wait_until(
        || async {
            desk.h
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == desk.id)
                .filter(|space| space.lease.owner == owner)
                .map(|_| ())
        },
        Duration::from_secs(3),
    )
    .await;
}

async fn wait_pointer(desk: &Desk, needle: &str) {
    wait_until(
        || async {
            desk.h
                .observed_pointer()
                .iter()
                .any(|item| item.contains(needle))
                .then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
}

async fn wait_drag_started(desk: &Desk) {
    wait_until(
        || async {
            let pointer = desk.h.observed_pointer();
            let down = pointer.iter().any(|item| item.contains("Down("));
            let moves = pointer.iter().filter(|item| item.contains("Move(")).count();
            (down && moves >= 2).then_some(())
        },
        Duration::from_secs(3),
    )
    .await;
}

fn last_pointer_is_up(desk: &Desk) -> bool {
    desk.h
        .observed_pointer()
        .last()
        .is_some_and(|item| item.contains("Up("))
}

fn spawn_script(
    desk: &Desk,
    script: &str,
    seconds: u64,
    cancel: CancellationToken,
) -> tokio::task::JoinHandle<pasokon::codemode::Report> {
    let client = desk.client();
    let script = script.to_string();
    tokio::spawn(async move {
        codemode::run(&client, script, Duration::from_secs(seconds), cancel).await
    })
}

async fn report_json(handle: tokio::task::JoinHandle<pasokon::codemode::Report>) -> Value {
    let report = tokio::time::timeout(Duration::from_secs(6), handle)
        .await
        .expect("script finished in time")
        .expect("script joined");
    serde_json::to_value(&report).expect("report JSON")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn person_takeover_during_call_stops_and_skips_catch_finally() {
    let desk = desk().await;
    let handle = spawn_script(
        &desk,
        "try {\nawait pasokon.drag({ fromX: 0, fromY: 0, toX: 1000, toY: 0 });\nconsole.log('after');\n} catch (e) { console.log('caught ' + e.code); await pasokon.getScreenSize(); } finally { console.log('finally'); }\nreturn 'done';",
        5,
        CancellationToken::new(),
    );
    wait_drag_started(&desk).await;
    take_op(&desk).await;
    let value = report_json(handle).await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("human_in_control"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("Human is in control."),
        "{value}"
    );
    assert_eq!(value["logs"], json!([]), "{value}");
    assert_eq!(value["callsMade"], json!(1), "{value}");
    assert!(last_pointer_is_up(&desk), "{:?}", desk.h.observed_pointer());
    let count = desk.h.observed_pointer().len();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(
        desk.h.observed_pointer().len(),
        count,
        "a call ran after the stop"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn person_takeover_between_calls_stops_at_next_call() {
    let desk = desk().await;
    let handle = spawn_script(
        &desk,
        "await pasokon.moveMouse({ x: 1, y: 2 });\nawait sleep(400);\ntry {\nawait pasokon.getScreenSize();\nconsole.log('after');\n} catch (e) { console.log('caught ' + e.code); } finally { console.log('finally'); }\nreturn 'done';",
        5,
        CancellationToken::new(),
    );
    wait_pointer(&desk, "Move(").await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    take_op(&desk).await;
    let value = report_json(handle).await;
    assert_eq!(value["error"]["code"], json!("human_in_control"), "{value}");
    assert_eq!(value["logs"], json!([]), "{value}");
    assert_eq!(value["callsMade"], json!(2), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn take_and_hand_back_between_calls_is_refused() {
    let desk = desk().await;
    let handle = spawn_script(
        &desk,
        "await pasokon.moveMouse({ x: 1, y: 2 });\nawait sleep(400);\ntry {\nawait pasokon.click({ x: 5, y: 6 });\nconsole.log('after');\n} catch (e) { console.log('caught ' + e.code); } finally { console.log('finally'); }\nreturn 'done';",
        5,
        CancellationToken::new(),
    );
    wait_pointer(&desk, "Move(").await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let taken = desk.h.hub.take(desk.id).await.expect("take");
    desk.h
        .hub
        .hand_back(desk.id, taken.epoch, None)
        .expect("hand back");
    let value = report_json(handle).await;
    assert_eq!(value["error"]["code"], json!("human_in_control"), "{value}");
    assert_eq!(value["logs"], json!([]), "{value}");
    assert_eq!(value["callsMade"], json!(2), "{value}");
    assert!(
        !desk
            .h
            .observed_pointer()
            .iter()
            .any(|item| item.contains("Click(")),
        "the stale call reached the desktop"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_returns_note_or_null() {
    for (note, expected) in [
        ("please continue", json!("please continue")),
        ("", Value::Null),
    ] {
        let desk = desk().await;
        let handle = spawn_script(
            &desk,
            "return await pasokon.requestHumanTakeover({ reason: 'sign in', timeoutSeconds: 30 });",
            5,
            CancellationToken::new(),
        );
        wait_owner(&desk, Owner::AgentRequestedHuman).await;
        take_op(&desk).await;
        hand_back_op(&desk, note).await;
        let value = report_json(handle).await;
        assert_eq!(value["ok"], json!(true), "{value}");
        assert_eq!(
            value["result"],
            json!({"handedBack": true, "humanNote": expected}),
            "{value}"
        );
        assert_eq!(value["callsMade"], json!(1), "{value}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_joins_two_notes() {
    let desk = desk().await;
    let first = desk.h.hub.take(desk.id).await.expect("take one");
    desk.h
        .hub
        .hand_back(desk.id, first.epoch, Some(Private::new("first")))
        .expect("hand back one");
    let handle = spawn_script(
        &desk,
        "return await pasokon.requestHumanTakeover({ reason: 'sign in', timeoutSeconds: 30 });",
        5,
        CancellationToken::new(),
    );
    wait_owner(&desk, Owner::AgentRequestedHuman).await;
    take_op(&desk).await;
    hand_back_op(&desk, "second").await;
    let value = report_json(handle).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(
        value["result"],
        json!({"handedBack": true, "humanNote": "first\nsecond"}),
        "{value}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_does_not_use_the_script_timeout() {
    let desk = desk().await;
    let started = Instant::now();
    let handle = spawn_script(
        &desk,
        "return await pasokon.requestHumanTakeover({ reason: 'wait', timeoutSeconds: 30 });",
        1,
        CancellationToken::new(),
    );
    wait_owner(&desk, Owner::AgentRequestedHuman).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    take_op(&desk).await;
    hand_back_op(&desk, "done").await;
    let value = report_json(handle).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(
        value["result"],
        json!({"handedBack": true, "humanNote": "done"}),
        "{value}"
    );
    assert!(started.elapsed() >= Duration::from_millis(1500));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_times_out_when_nobody_comes() {
    let desk = desk().await;
    let handle = spawn_script(
        &desk,
        "return await pasokon.requestHumanTakeover({ reason: 'wait', timeoutSeconds: 1 });",
        5,
        CancellationToken::new(),
    );
    wait_owner(&desk, Owner::AgentRequestedHuman).await;
    desk.h.clock.advance(1_001);
    let now = 1_000_000 + 1_001;
    desk.h.hub.tick(now).await;
    let value = report_json(handle).await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("takeover_timeout"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("Nobody answered in time. Do not ask again. Try your work again later."),
        "{value}"
    );
    assert_eq!(value["callsMade"], json!(1), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_waits_for_another_call_first() {
    let desk = desk().await;
    let started = Instant::now();
    let handle = spawn_script(
        &desk,
        "const slow = pasokon.exec({ command: 'sleep 350', timeoutSeconds: 30 });\nconst ask = pasokon.requestHumanTakeover({ reason: 'help', timeoutSeconds: 30 });\nawait ask;\nawait slow;\nreturn 'ok';",
        5,
        CancellationToken::new(),
    );
    wait_owner(&desk, Owner::AgentRequestedHuman).await;
    assert!(
        started.elapsed() >= Duration::from_millis(200),
        "the takeover request did not wait for the running call: {:?}",
        started.elapsed()
    );
    take_op(&desk).await;
    hand_back_op(&desk, "done").await;
    let value = report_json(handle).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!("ok"), "{value}");
    assert_eq!(value["callsMade"], json!(2), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn busy_loop_beside_takeover_still_ends() {
    let desk = desk().await;
    let started = Instant::now();
    let handle = spawn_script(
        &desk,
        "pasokon.requestHumanTakeover({ reason: 'help', timeoutSeconds: 30 });\nawait sleep(300);\nwhile (true) {}",
        1,
        CancellationToken::new(),
    );
    wait_owner(&desk, Owner::AgentRequestedHuman).await;
    let value = report_json(handle).await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("The script ran out of time."),
        "{value}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "the busy loop did not stop promptly: {:?}",
        started.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropped_run_and_cancel_stop_calls_and_threads() {
    let desk = desk().await;
    let handle = spawn_script(
        &desk,
        "return await pasokon.exec({ command: 'sleep 300000', timeoutSeconds: 600 });",
        10,
        CancellationToken::new(),
    );
    wait_until(
        || async { desk.h.mock.state.last_pid().map(|_| ()) },
        Duration::from_secs(3),
    )
    .await;
    let pid = desk.h.mock.state.last_pid().expect("pid");
    handle.abort();
    let _ = handle.await;
    wait_until(
        || async {
            desk.h
                .mock
                .state
                .signals()
                .contains(&(pid, cua_spacesd_client::pb::Signal::Kill as i32, true))
                .then_some(())
        },
        Duration::from_secs(2),
    )
    .await;

    let cancel = CancellationToken::new();
    let handle = spawn_script(
        &desk,
        "return await pasokon.exec({ command: 'sleep 300000', timeoutSeconds: 600 });",
        10,
        cancel.clone(),
    );
    wait_until(
        || async { (desk.h.mock.state.started_processes().len() >= 2).then_some(()) },
        Duration::from_secs(3),
    )
    .await;
    let pid = desk.h.mock.state.last_pid().expect("pid");
    cancel.cancel();
    let value = report_json(handle).await;
    assert_eq!(value["error"]["code"], json!("cancelled"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("The script was cancelled."),
        "{value}"
    );
    wait_until(
        || async {
            desk.h
                .mock
                .state
                .signals()
                .contains(&(pid, cua_spacesd_client::pb::Signal::Kill as i32, true))
                .then_some(())
        },
        Duration::from_secs(2),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_stops_on_human_in_control_error() {
    let desk = desk().await;
    let handle = spawn_script(
        &desk,
        "await sleep(250);\nreturn await pasokon.requestHumanTakeover({ reason: 'mine', timeoutSeconds: 30 });",
        5,
        CancellationToken::new(),
    );
    tokio::time::sleep(Duration::from_millis(80)).await;
    desk.h
        .hub
        .request_human(
            desk.id,
            pasokon_core::AgentRef {
                id: "agent-b".to_string(),
                label: "Agent B".to_string(),
            },
            Private::new("busy"),
            60_000,
        )
        .expect("other request");
    let value = report_json(handle).await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("human_in_control"), "{value}");
    assert_eq!(value["callsMade"], json!(1), "{value}");
}

#[cfg(target_os = "macos")]
fn thread_count() -> Option<usize> {
    let output = std::process::Command::new("ps")
        .args(["-M", &std::process::id().to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    Some(text.lines().count().saturating_sub(1))
}

#[cfg(target_os = "linux")]
fn thread_count() -> Option<usize> {
    std::fs::read_dir("/proc/self/task")
        .ok()
        .map(|dir| dir.count())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn thread_count() -> Option<usize> {
    None
}

#[test]
fn dropped_run_thread_is_gone_within_a_second() {
    let exe = std::env::current_exe().expect("test binary");
    let output = std::process::Command::new(exe)
        .env("PASOKON_CODEMODE_THREAD_CHECK", "1")
        .args(["--exact", "control::thread_gone_inner", "--test-threads=1"])
        .output()
        .expect("run isolated thread check");
    assert!(
        output.status.success(),
        "isolated check failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thread_gone_inner() {
    if std::env::var("PASOKON_CODEMODE_THREAD_CHECK")
        .ok()
        .as_deref()
        != Some("1")
    {
        return;
    }
    let desk = desk().await;
    let baseline = thread_count();
    let handle = spawn_script(
        &desk,
        "return await pasokon.exec({ command: 'sleep 300000', timeoutSeconds: 600 });",
        10,
        CancellationToken::new(),
    );
    wait_until(
        || async { desk.h.mock.state.last_pid().map(|_| ()) },
        Duration::from_secs(3),
    )
    .await;
    let live = thread_count();
    if let (Some(before), Some(during)) = (baseline, live) {
        assert!(
            during > before,
            "the script thread did not start: {before} -> {during}"
        );
    }
    let started = Instant::now();
    handle.abort();
    let _ = handle.await;
    if let Some(before) = baseline {
        wait_until(
            || async { (thread_count().is_some_and(|count| count <= before)).then_some(()) },
            Duration::from_secs(1),
        )
        .await;
    }
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "thread took too long"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_human_takeover_handed_back_clears_a_waiting_note() {
    let desk = desk().await;
    let taken = desk.h.hub.take(desk.id).await.expect("take");
    desk.h
        .hub
        .hand_back(desk.id, taken.epoch, Some(Private::new("FIRST-SECRET")))
        .expect("hand back");
    let handle = spawn_script(
        &desk,
        "const answer = await pasokon.requestHumanTakeover({ reason: 'help', timeoutSeconds: 30 }); return answer.handedBack;",
        5,
        CancellationToken::new(),
    );
    wait_owner(&desk, Owner::AgentRequestedHuman).await;
    take_op(&desk).await;
    hand_back_op(&desk, "SECOND-SECRET").await;
    let value = report_json(handle).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!(true), "{value}");
    assert!(value.get("noteWaiting").is_none(), "{value}");
    let text = serde_json::to_string(&value).expect("report JSON");
    assert!(!text.contains("FIRST-SECRET"), "note text leaked: {text}");
    assert!(!text.contains("SECOND-SECRET"), "note text leaked: {text}");
}
