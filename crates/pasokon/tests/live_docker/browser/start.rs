use std::time::{Duration, Instant};

use cua_spacesd_client::{Command as CuaCommand, SpacesdClient};
use pasokon_core::SpaceId;
use serde_json::json;

use super::support::{
    NO_PAGE_OPEN, chromium_count, chromium_sessions, exec_ok, exec_text, listening_ports,
    raw_python, spawn_open, tool_error, tool_result, valid_tab_id,
};
use crate::tools::{Deploy, tool, tool_ok};

const LOCK_HOLDER: &str = r#"import fcntl, time
profile = "/home/cua/.pasokon/browser"
handle = open(profile + "/.pasokon-lock", "a+")
fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
open("/tmp/pasokon-lock-held", "w").write("1")
time.sleep(2.0)
"#;

async fn install_stale_profile(raw: &SpacesdClient, pid: u32) {
    let script = format!(
        r#"import os
profile = '/home/cua/.pasokon/browser'
os.makedirs(profile, mode=0o700, exist_ok=True)
lock = profile + '/SingletonLock'
if os.path.lexists(lock):
    os.unlink(lock)
os.symlink('stale-{}', lock)
open(profile + '/DevToolsActivePort', 'w').write(
    '18765\n/devtools/browser/wrong\n')
"#,
        pid
    );
    assert!(raw_python(raw, &script).await, "install stale profile");
}

pub async fn run(deploy: &Deploy, raw: &SpacesdClient, id: SpaceId, base: &str) {
    let state = tool_ok(deploy, id, "browser_state", json!({})).await;
    assert_eq!(state, json!({"tabs": [], "page": null}));
    assert_eq!(chromium_count(deploy, id).await, 0, "no browser yet");
    let without_open = [
        ("browser_click", json!({"selector": "#go"})),
        ("browser_type", json!({"text": "x"})),
        ("browser_eval", json!({"script": "1"})),
    ];
    for (name, args) in without_open {
        let response = tool(deploy, id, name, args).await;
        tool_error(&response, 400, "invalid_input", NO_PAGE_OPEN).await;
    }
    assert_eq!(chromium_count(deploy, id).await, 0, "still no browser");

    let sleeper = raw
        .spawn(CuaCommand::new("sleep").arg("60"))
        .await
        .expect("spawn sleeper");
    let sleeper_pid = sleeper.pid();
    drop(sleeper);
    install_stale_profile(raw, sleeper_pid).await;

    let before_ports = listening_ports();
    let holder = raw
        .spawn(CuaCommand::new("python3").arg("-c").arg(LOCK_HOLDER))
        .await
        .expect("spawn lock holder");
    drop(holder);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !exec_ok(raw, "test -f /tmp/pasokon-lock-held").await {
        assert!(Instant::now() < deadline, "lock holder never locked");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let started = Instant::now();
    let first_task = spawn_open(deploy, id, &format!("{base}/"));
    let second_task = spawn_open(deploy, id, &format!("{base}/page2.html"));
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(
        chromium_count(deploy, id).await,
        0,
        "the browser must wait for the profile lock"
    );
    let first = tool_result(&first_task.await.expect("first open task")).await;
    let second = tool_result(&second_task.await.expect("second open task")).await;
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(1200),
        "both opens waited for the profile lock: {elapsed:?}"
    );
    assert!(valid_tab_id(first["tabId"].as_str().unwrap_or("")));
    assert!(valid_tab_id(second["tabId"].as_str().unwrap_or("")));
    assert_ne!(first["tabId"], second["tabId"]);
    assert_eq!(chromium_count(deploy, id).await, 1, "one chromium browser");
    assert_eq!(
        chromium_sessions(deploy, id).await,
        (1, 1),
        "chromium runs in its own session"
    );
    let after_ports = listening_ports();
    let added: Vec<String> = after_ports.difference(&before_ports).cloned().collect();
    assert!(added.is_empty(), "new Mac listening ports: {added:?}");

    let port_text = exec_text(
        deploy,
        id,
        "head -n 1 /home/cua/.pasokon/browser/DevToolsActivePort",
    )
    .await;
    let devtools_port: u16 = port_text.trim().parse().expect("devtools port");
    let ss = exec_text(deploy, id, "ss -ltn").await;
    let loopback = format!("127.0.0.1:{devtools_port}");
    assert!(ss.lines().any(|line| line.contains(&loopback)), "ss: {ss}");
    for line in ss
        .lines()
        .filter(|line| line.contains(&devtools_port.to_string()))
    {
        assert!(
            line.contains(&loopback),
            "not desktop loopback only: {line}"
        );
    }
    assert!(
        !after_ports
            .iter()
            .any(|addr| addr.ends_with(&format!(":{devtools_port}"))),
        "browser port must not listen on this Mac: {after_ports:?}"
    );
}
