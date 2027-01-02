//! Filling a login on pages that act while they are filled, or are built in an odd way.

use std::time::{Duration, Instant};

use cua_spacesd_client::{Command as CuaCommand, SpacesdClient, UploadOptions};
use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::login::{assert_error, fill, healthy, look, ok_result, open};
use crate::tools::{Deploy, tool_ok};

const SERVER_PATH: &str = "/home/cua/.pasokon/login_odd_server.py";
const SERVER_PY: &str = include_str!("login_odd_server.py");
const PORT: u16 = 18768;
const PASSWORD: &str = "PASOKON_ODD_MARKER_71c2";
const LOGIN: [Option<&str>; 3] = [Some("odd-user"), Some(PASSWORD), None];
const CODE: [Option<&str>; 3] = [None, None, Some("123456")];

async fn start(raw: &SpacesdClient) {
    let options = UploadOptions {
        create_parents: true,
        run_as: Some("cua".to_string()),
        ..Default::default()
    };
    raw.upload(SERVER_PATH, SERVER_PY, options)
        .await
        .expect("upload odd login server");
    let command = CuaCommand::new("python3")
        .arg(SERVER_PATH)
        .arg(PORT.to_string());
    drop(raw.spawn(command).await.expect("spawn odd login server"));
    let deadline = Instant::now() + Duration::from_secs(8);
    while !healthy(raw, PORT).await {
        assert!(Instant::now() < deadline, "odd login server unhealthy");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// What the page sent since the last look, once `count` requests are there and time for one more.
async fn sent(raw: &SpacesdClient, count: usize) -> Value {
    let script = format!(
        "import json, time, urllib.request as u\n\
         got = []\n\
         end = time.time() + 5\n\
         while True:\n    \
             got += json.load(u.urlopen('http://127.0.0.1:{PORT}/sent'))\n    \
             if len(got) >= {count} or time.time() > end: break\n    \
             time.sleep(0.05)\n\
         time.sleep(0.4)\n\
         got += json.load(u.urlopen('http://127.0.0.1:{PORT}/sent'))\n\
         print(json.dumps(got))"
    );
    let command = CuaCommand::new("python3").arg("-c").arg(script);
    let output = raw
        .run(command.timeout(Duration::from_secs(10)))
        .await
        .expect("read what was sent");
    assert!(output.success(), "{}", output.stderr_str());
    serde_json::from_str(output.stdout_str().trim()).expect("sent json")
}

pub async fn run(deploy: &Deploy, raw: &SpacesdClient, id: SpaceId) {
    start(raw).await;
    let origin = format!("http://127.0.0.1:{PORT}");
    let page = |name: &str| format!("{origin}/{name}");
    let none = [None, None, None];

    // A field that turns into one that shows its value never keeps the password.
    for (name, code) in [
        ("show_on_user", "not_password"),
        ("show_on_focus", "not_password"),
        ("show_on_input", "not_password"),
        ("gone_on_user", "page_changed"),
        ("fieldset", "no_login"),
        ("sandbox", "other_origin"),
    ] {
        let tab = open(deploy, id, &page(name)).await;
        let answer = fill(raw, &tab, &origin, none, LOGIN, true).await;
        assert_error(&answer, code);
        let state = tool_ok(deploy, id, "browser_state", json!({"tabId": tab})).await;
        assert!(!state.to_string().contains(PASSWORD), "{name} shows it");
        assert_eq!(sent(raw, 0).await, json!([]), "{name}");
    }
    let tab = open(deploy, id, &page("sandbox")).await;
    assert_error(&look(raw, &tab, None, None, None).await, "no_login");

    // What is sent, how often, and whether the answer says so.
    let whole = format!("user=odd-user&pass={PASSWORD}");
    let clobbered = format!("{whole}&elements=&requestSubmit=");
    let digits = "b0=1&b1=2&b2=3&b3=4&b4=5&b5=6";
    for (name, values, submitted, want) in [
        ("own_button", LOGIN, true, json!([["/sent?own", ""]])),
        ("unchecked", LOGIN, false, json!([])),
        ("first_box", CODE, true, json!([["/sent", digits]])),
        ("sends_itself", CODE, true, json!([["/sent", digits]])),
        ("shadow_no_form", LOGIN, true, json!([["/sent?enter", ""]])),
        (
            "named_like_ours",
            LOGIN,
            true,
            json!([["/sent", clobbered]]),
        ),
        ("closes", LOGIN, true, json!([])),
    ] {
        let tab = open(deploy, id, &page(name)).await;
        let answer = fill(raw, &tab, &origin, none, values, true).await;
        assert_eq!(ok_result(&answer)["submitted"], json!(submitted), "{name}");
        let count = want.as_array().map_or(0, Vec::len);
        assert_eq!(sent(raw, count).await, want, "{name}");
    }
}
