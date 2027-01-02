use std::time::{Duration, Instant};

use cua_spacesd_client::{Command as CuaCommand, SpacesdClient, UploadOptions};
use pasokon_core::SpaceId;
use serde_json::{Value, json};

use super::support::{evaluate, open_tab};
use crate::tools::{Deploy, tool_ok};

const CHROME: &str = include_str!("../../../src/daemon/desktop/browser/helper/chrome.py");
const CDP: &str = include_str!("../../../src/daemon/desktop/browser/helper/cdp.py");
const OPEN: &str = include_str!("../../../src/daemon/desktop/browser/helper/open.py");
const STATE: &str = include_str!("../../../src/daemon/desktop/browser/helper/state.py");
const ACT: &str = include_str!("../../../src/daemon/desktop/browser/helper/act.py");
const LOGIN: &str = include_str!("../../../src/daemon/desktop/browser/helper/login.py");
const MAIN: &str = include_str!("../../../src/daemon/desktop/browser/helper/main.py");
const JS_STATE: &str = include_str!("../../../src/daemon/desktop/browser/helper/js/state.js");
const JS_CLICK: &str = include_str!("../../../src/daemon/desktop/browser/helper/js/click.js");
const JS_TYPE: &str = include_str!("../../../src/daemon/desktop/browser/helper/js/type.js");
const JS_LOGIN_FIND: &str =
    include_str!("../../../src/daemon/desktop/browser/helper/js/login_find.js");
const JS_LOGIN: &str = include_str!("../../../src/daemon/desktop/browser/helper/js/login.js");

const LOGIN_SERVER_PATH: &str = "/home/cua/.pasokon/login_server.py";
const LOGIN_SERVER_PY: &str = include_str!("login_server.py");
const PORT_A: u16 = 18766;
const PORT_B: u16 = 18767;
const MARKER: &str = "PASOKON_LOGIN_MARKER_9f3a";

fn program() -> String {
    let mut text = String::new();
    text.push_str(CHROME);
    text.push('\n');
    text.push_str(CDP);
    text.push('\n');
    for (name, source) in [
        ("STATE_JS", JS_STATE),
        ("CLICK_JS", JS_CLICK),
        ("TYPE_JS", JS_TYPE),
    ] {
        text.push_str(name);
        text.push_str(" = r\"\"\"");
        text.push_str(source);
        text.push_str("\"\"\"\n");
    }
    text.push_str("LOGIN_JS = r\"\"\"");
    text.push_str(JS_LOGIN_FIND);
    text.push('\n');
    text.push_str(JS_LOGIN);
    text.push_str("\"\"\"\n");
    for source in [OPEN, STATE, ACT, LOGIN, MAIN] {
        text.push_str(source);
        text.push('\n');
    }
    text
}

async fn healthy(raw: &SpacesdClient, port: u16) -> bool {
    let script = format!(
        "import urllib.request as u; print(u.urlopen('http://127.0.0.1:{port}/health', \
         timeout=1).status)"
    );
    raw.run(
        CuaCommand::new("python3")
            .arg("-c")
            .arg(script)
            .timeout(Duration::from_secs(3)),
    )
    .await
    .is_ok_and(|output| output.success())
}

async fn reset_server(raw: &SpacesdClient, port: u16) {
    let script = format!(
        "import urllib.request as u; \
         u.urlopen(u.Request('http://127.0.0.1:{port}/reset', data=b'x', method='POST')).read()"
    );
    let output = raw
        .run(
            CuaCommand::new("python3")
                .arg("-c")
                .arg(script)
                .timeout(Duration::from_secs(5)),
        )
        .await
        .expect("reset login server");
    assert!(
        output.success(),
        "reset login server: {}",
        output.stderr_str()
    );
}

async fn start_login_servers(raw: &SpacesdClient) {
    raw.upload(
        LOGIN_SERVER_PATH,
        LOGIN_SERVER_PY,
        UploadOptions {
            create_parents: true,
            run_as: Some("cua".to_string()),
            ..Default::default()
        },
    )
    .await
    .expect("upload login server");
    for port in [PORT_A, PORT_B] {
        if !healthy(raw, port).await {
            let handle = raw
                .spawn(
                    CuaCommand::new("python3")
                        .arg("-u")
                        .arg(LOGIN_SERVER_PATH)
                        .arg(port.to_string()),
                )
                .await
                .expect("spawn login server");
            drop(handle);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    for port in [PORT_A, PORT_B] {
        while !healthy(raw, port).await {
            assert!(Instant::now() < deadline, "login server {port} unhealthy");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        reset_server(raw, port).await;
    }
}

async fn run_helper(raw: &SpacesdClient, request: Value) -> Value {
    let command = CuaCommand::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(program())
        .stdin(true)
        .timeout(Duration::from_secs(30));
    let handle = raw.spawn(command).await.expect("spawn helper");
    let bytes = serde_json::to_vec(&request).expect("request json");
    handle.write_stdin(bytes).await.expect("write helper stdin");
    handle.close_stdin().await.expect("close helper stdin");
    let output = handle.wait().await.expect("wait helper");
    assert!(output.success(), "helper failed: {}", output.stderr_str());
    serde_json::from_slice(&output.stdout).expect("helper answer json")
}

fn ok_result(answer: &Value) -> &Value {
    assert_eq!(answer["ok"], json!(true), "{answer}");
    &answer["result"]
}

fn assert_error(answer: &Value, code: &str) {
    assert_eq!(answer, &json!({"ok": false, "error": code}), "{answer}");
}

async fn look(
    raw: &SpacesdClient,
    tab: &str,
    username_selector: Option<&str>,
    password_selector: Option<&str>,
    code_selector: Option<&str>,
) -> Value {
    run_helper(
        raw,
        json!({
            "tool": "login_look",
            "tabId": tab,
            "usernameSelector": username_selector,
            "passwordSelector": password_selector,
            "codeSelector": code_selector,
        }),
    )
    .await
}

async fn fill(
    raw: &SpacesdClient,
    tab: &str,
    origin: &str,
    username_selector: Option<&str>,
    password_selector: Option<&str>,
    code_selector: Option<&str>,
    username: Option<&str>,
    password: Option<&str>,
    code: Option<&str>,
    submit: bool,
) -> Value {
    run_helper(
        raw,
        json!({
            "tool": "login_fill",
            "tabId": tab,
            "origin": origin,
            "usernameSelector": username_selector,
            "passwordSelector": password_selector,
            "codeSelector": code_selector,
            "username": username,
            "password": password,
            "code": code,
            "submit": submit,
        }),
    )
    .await
}

async fn open(deploy: &Deploy, id: SpaceId, url: &str) -> String {
    let page = open_tab(deploy, id, url, false).await;
    page["tabId"].as_str().expect("tabId").to_string()
}

async fn wait_title(deploy: &Deploy, id: SpaceId, tab: &str, title: &str) {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let state = tool_ok(deploy, id, "browser_state", json!({"tabId": tab})).await;
        let current = state["page"]["title"].as_str().unwrap_or("");
        if current == title {
            return;
        }
        assert!(Instant::now() < deadline, "title never {title}: {state}");
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

async fn wait_origin(deploy: &Deploy, id: SpaceId, tab: &str, origin: &str) {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let value = evaluate(deploy, id, tab, "location.origin").await;
        if value["value"] == origin {
            return;
        }
        assert!(Instant::now() < deadline, "origin never {origin}: {value}");
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

async fn wait_js_true(deploy: &Deploy, id: SpaceId, tab: &str, script: &str) {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let value = evaluate(deploy, id, tab, script).await;
        if value["value"] == json!(true) {
            return;
        }
        assert!(Instant::now() < deadline, "script never true: {script}");
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

async fn fetch_recorded(raw: &SpacesdClient, port: u16) -> Value {
    let script = format!(
        "import urllib.request as u; \
         print(u.urlopen('http://127.0.0.1:{port}/recorded').read().decode())"
    );
    let output = raw
        .run(
            CuaCommand::new("python3")
                .arg("-c")
                .arg(script)
                .timeout(Duration::from_secs(5)),
        )
        .await
        .expect("fetch recorded");
    assert!(output.success(), "fetch recorded: {}", output.stderr_str());
    serde_json::from_str(output.stdout_str().trim()).expect("recorded json")
}

async fn wait_record(raw: &SpacesdClient, port: u16, case: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let body = fetch_recorded(raw, port).await;
        if let Some(record) = body["records"]
            .as_array()
            .and_then(|list| list.iter().find(|item| item["case"] == case))
        {
            return record["fields"].clone();
        }
        assert!(Instant::now() < deadline, "no record {case}: {body}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn wait_event(raw: &SpacesdClient, port: u16, case: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let body = fetch_recorded(raw, port).await;
        if let Some(event) = body["events"]
            .as_array()
            .and_then(|list| list.iter().find(|item| item["case"] == case))
        {
            return event.clone();
        }
        assert!(Instant::now() < deadline, "no event {case}: {body}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn value_of(deploy: &Deploy, id: SpaceId, tab: &str, script: &str) -> Value {
    evaluate(deploy, id, tab, script).await["value"].clone()
}

pub async fn run(deploy: &Deploy, raw: &SpacesdClient, id: SpaceId) {
    pasokon::daemon::log::capture_start();
    start_login_servers(raw).await;
    let origin_a = format!("http://127.0.0.1:{PORT_A}");
    let origin_b = format!("http://127.0.0.1:{PORT_B}");

    // A plain form fills and submits; the server gets exactly these values.
    let tab = open(deploy, id, &format!("{origin_a}/plain.html")).await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(
        ok_result(&looked),
        &json!({"tabId": tab, "origin": origin_a,
                "username": true, "password": true, "code": false})
    );
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("plain-user"),
        Some("plain-pass-123"),
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "plain").await,
        json!({"user": "plain-user", "pass": "plain-pass-123"})
    );

    // Tracker: an own value property on the node and state set from input events.
    let tab = open(deploy, id, &format!("{origin_a}/tracker.html")).await;
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("track-user"),
        Some("track-pass"),
        None,
        false,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": false})
    );
    let state_text = value_of(deploy, id, &tab, "JSON.stringify(window.state)").await;
    let state: Value =
        serde_json::from_str(state_text.as_str().expect("state string")).expect("state json");
    assert_eq!(
        state,
        json!({"user": "track-user", "pass": "track-pass"}),
        "state {state}"
    );
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("track-user"),
        Some("track-pass"),
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "tracker").await,
        json!({"user": "track-user", "pass": "track-pass"})
    );

    // User name first, password on the next page, then the code.
    let tab = open(deploy, id, &format!("{origin_a}/user_first.html")).await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(ok_result(&looked)["username"], json!(true));
    assert_eq!(ok_result(&looked)["password"], json!(false));
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("flow-user"),
        None,
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Password Step").await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(ok_result(&looked)["username"], json!(false));
    assert_eq!(ok_result(&looked)["password"], json!(true));
    assert_eq!(ok_result(&looked)["code"], json!(false));
    let marker_password = format!("{MARKER} Grüße 😀 \"'\\");
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        None,
        Some(&marker_password),
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["password"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Code Step").await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(ok_result(&looked)["code"], json!(true));
    assert_eq!(ok_result(&looked)["password"], json!(false));
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        None,
        None,
        Some("123456"),
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["code"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Done").await;
    assert_eq!(
        wait_record(raw, PORT_A, "flow").await,
        json!({"username": "flow-user", "password": marker_password, "code": "123456"})
    );

    // Six boxes, one digit each.
    let tab = open(deploy, id, &format!("{origin_a}/six.html")).await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(
        ok_result(&looked),
        &json!({"tabId": tab, "origin": origin_a,
                "username": false, "password": false, "code": true})
    );
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        None,
        None,
        Some("123456"),
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["code"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "six").await,
        json!({"b1": "1", "b2": "2", "b3": "3", "b4": "4", "b5": "5", "b6": "6"})
    );

    // A login beside a sign-up form.
    let tab = open(deploy, id, &format!("{origin_a}/beside.html")).await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(ok_result(&looked)["username"], json!(true));
    assert_eq!(ok_result(&looked)["password"], json!(true));
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("beside-user"),
        Some("beside-pass"),
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "beside").await,
        json!({"login_user": "beside-user", "login_pass": "beside-pass"})
    );

    // Two password fields are ambiguous; a current-password one wins.
    let tab = open(deploy, id, &format!("{origin_a}/two_passwords.html")).await;
    assert_error(&look(raw, &tab, None, None, None).await, "ambiguous");
    let answer = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("two-user"),
        Some("two-pass"),
        None,
        false,
    )
    .await;
    assert_error(&answer, "ambiguous");
    assert_eq!(
        value_of(deploy, id, &tab, "document.getElementById('pass1').value").await,
        json!("")
    );
    let tab = open(deploy, id, &format!("{origin_a}/current_password.html")).await;
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("cur-user"),
        Some("cur-pass"),
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "current").await,
        json!({"user": "cur-user", "pass1": "", "pass2": "cur-pass"})
    );

    // No form: Enter after the focus check.
    let tab = open(deploy, id, &format!("{origin_a}/noform.html")).await;
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("noform-user"),
        Some("noform-pass"),
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": true})
    );
    assert_eq!(
        wait_event(raw, PORT_A, "noform").await,
        json!({"case": "noform", "user": "noform-user", "pass": "noform-pass"})
    );

    // A button enabled only after input.
    let tab = open(deploy, id, &format!("{origin_a}/enable_button.html")).await;
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("enable-user"),
        Some("enable-pass"),
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "enable").await,
        json!({"user": "enable-user", "pass": "enable-pass"})
    );

    // A button that stays disabled.
    let tab = open(deploy, id, &format!("{origin_a}/stay_disabled.html")).await;
    let started = Instant::now();
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("stay-user"),
        Some("stay-pass"),
        None,
        true,
    )
    .await;
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "waited for the button: {:?}",
        started.elapsed()
    );
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": false})
    );
    assert_eq!(
        value_of(deploy, id, &tab, "document.getElementById('user').value").await,
        json!("stay-user")
    );

    // Hidden, read-only and disabled fields are ignored.
    let tab = open(deploy, id, &format!("{origin_a}/ignored.html")).await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(
        ok_result(&looked),
        &json!({"tabId": tab, "origin": origin_a,
                "username": true, "password": true, "code": false})
    );
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("ignored-user"),
        Some("ignored-pass"),
        Some("999999"),
        false,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": false})
    );
    for selector in [
        "#hidden-user",
        "#readonly-user",
        "#hidden-pass",
        "#readonly-pass",
        "#hidden-code",
        "#disabled-code",
    ] {
        let script = format!("document.querySelector('{selector}').value");
        assert_eq!(
            value_of(deploy, id, &tab, &script).await,
            json!(""),
            "{selector}"
        );
    }
    assert_eq!(
        value_of(
            deploy,
            id,
            &tab,
            "document.querySelector('#real-user').value"
        )
        .await,
        json!("ignored-user")
    );

    // An open shadow root.
    let tab = open(deploy, id, &format!("{origin_a}/shadow.html")).await;
    wait_js_true(
        deploy,
        id,
        &tab,
        "!!(document.querySelector('my-login') && \
         document.querySelector('my-login').shadowRoot && \
         document.querySelector('my-login').shadowRoot.querySelector('#shadow-user'))",
    )
    .await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(ok_result(&looked)["username"], json!(true), "{looked}");
    assert_eq!(ok_result(&looked)["password"], json!(true));
    assert_eq!(ok_result(&looked)["code"], json!(true));
    let looked = look(raw, &tab, None, Some("#shadow-pass"), None).await;
    assert_eq!(ok_result(&looked)["password"], json!(true));
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("shadow-user"),
        Some("shadow-pass"),
        Some("112233"),
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password", "code"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "shadow").await,
        json!({"shadow_user": "shadow-user", "shadow_pass": "shadow-pass",
               "shadow_code": "112233"})
    );

    // Frames of the same and the other origin are never entered.
    let tab = open(deploy, id, &format!("{origin_a}/frame_same.html")).await;
    wait_js_true(
        deploy,
        id,
        &tab,
        "!!(document.querySelector('#frame').contentDocument && \
         document.querySelector('#frame').contentDocument.querySelector('#user'))",
    )
    .await;
    assert_error(&look(raw, &tab, None, None, None).await, "no_login");
    let tab = open(deploy, id, &format!("{origin_a}/frame_other.html")).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_error(&look(raw, &tab, None, None, None).await, "no_login");

    // The wrong origin fills nothing; the page records every input event.
    let tab = open(deploy, id, &format!("{origin_b}/wrong_origin.html")).await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(ok_result(&looked)["origin"], json!(origin_b));
    let answer = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("wrong-user"),
        Some("wrong-pass"),
        None,
        true,
    )
    .await;
    assert_error(&answer, "other_origin");
    assert_eq!(
        value_of(deploy, id, &tab, "window.__inputs.length").await,
        json!(0)
    );
    assert_eq!(
        value_of(deploy, id, &tab, "document.getElementById('user').value").await,
        json!("")
    );
    assert_eq!(
        value_of(deploy, id, &tab, "document.getElementById('pass').value").await,
        json!("")
    );

    // A page that goes to the other origin between look and fill.
    let tab = open(deploy, id, &format!("{origin_a}/plain.html")).await;
    assert_eq!(
        ok_result(&look(raw, &tab, None, None, None).await)["origin"],
        json!(origin_a)
    );
    let script = format!("location.href = '{origin_b}/wrong_origin.html'; 0");
    value_of(deploy, id, &tab, &script).await;
    wait_origin(deploy, id, &tab, &origin_b).await;
    wait_title(deploy, id, &tab, "Wrong Origin").await;
    let answer = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("gone-user"),
        Some("gone-pass"),
        None,
        false,
    )
    .await;
    assert_error(&answer, "other_origin");
    assert_eq!(
        value_of(deploy, id, &tab, "window.__inputs.length").await,
        json!(0)
    );

    // A page that overwrites value, location, querySelectorAll and Array.
    let tab = open(deploy, id, &format!("{origin_a}/hostile.html")).await;
    let looked = look(raw, &tab, None, None, None).await;
    assert_eq!(
        ok_result(&looked),
        &json!({"tabId": tab, "origin": origin_a,
                "username": true, "password": true, "code": true}),
        "{looked}"
    );
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("hostile-user"),
        Some("hostile-pass"),
        Some("654321"),
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password", "code"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "hostile").await,
        json!({"user": "hostile-user", "pass": "hostile-pass", "otp": "654321"})
    );

    // A password selector on a text field is refused.
    let tab = open(deploy, id, &format!("{origin_a}/plain.html")).await;
    assert_error(
        &look(raw, &tab, None, Some("#user"), None).await,
        "not_password",
    );
    let answer = fill(
        raw,
        &tab,
        &origin_a,
        None,
        Some("#user"),
        None,
        None,
        Some("selector-pass"),
        None,
        false,
    )
    .await;
    assert_error(&answer, "not_password");
    assert_eq!(
        value_of(deploy, id, &tab, "document.getElementById('user').value").await,
        json!("")
    );
    assert_eq!(
        value_of(deploy, id, &tab, "document.getElementById('pass').value").await,
        json!("")
    );

    // Umlauts, emoji and quotes in a password.
    let tab = open(deploy, id, &format!("{origin_a}/umlaut.html")).await;
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("umlaut-user"),
        Some(&marker_password),
        None,
        true,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password"], "submitted": true})
    );
    wait_title(deploy, id, &tab, "Submitted").await;
    assert_eq!(
        wait_record(raw, PORT_A, "umlaut").await,
        json!({"user": "umlaut-user", "pass": marker_password})
    );

    // browser_state shows neither password value nor the one-time code.
    let tab = open(deploy, id, &format!("{origin_a}/state.html")).await;
    let filled = fill(
        raw,
        &tab,
        &origin_a,
        None,
        None,
        None,
        Some("state-user"),
        Some(&marker_password),
        Some("654321"),
        false,
    )
    .await;
    assert_eq!(
        ok_result(&filled),
        &json!({"filled": ["username", "password", "code"], "submitted": false})
    );
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": tab})).await;
    let text = serde_json::to_string(&state).expect("state json");
    assert!(!text.contains(MARKER), "password marker in state: {text}");
    assert!(!text.contains("654321"), "code value in state: {text}");
    let elements = state["page"]["elements"].as_array().expect("elements");
    let pass = elements
        .iter()
        .find(|el| el["selector"] == "#pass")
        .expect("password element");
    assert_eq!(pass["role"], json!("password"));
    assert_eq!(pass["value"], json!(null));
    let otp = elements
        .iter()
        .find(|el| el["selector"] == "#otp")
        .expect("code element");
    assert_eq!(otp["role"], json!("textbox"));
    assert_eq!(otp["value"], json!(null));
    let user = elements
        .iter()
        .find(|el| el["selector"] == "#user")
        .expect("user element");
    assert_eq!(user["value"], json!("state-user"));

    // An opaque origin has no login.
    let tab = open(deploy, id, "about:blank").await;
    assert_error(&look(raw, &tab, None, None, None).await, "no_login");

    // After the live test: the marker password is in no ps, file or log.
    let ps = raw
        .run(
            CuaCommand::new("ps")
                .arg("-eo")
                .arg("args")
                .timeout(Duration::from_secs(5)),
        )
        .await
        .expect("desktop ps");
    assert!(
        !ps.stdout_str().contains(MARKER),
        "marker password in desktop ps"
    );
    let host_ps = std::process::Command::new("ps")
        .args(["-eo", "args"])
        .output()
        .expect("host ps");
    assert!(
        !String::from_utf8_lossy(&host_ps.stdout).contains(MARKER),
        "marker password in host ps"
    );
    let scan = r#"
import os
import sys
marker = os.environ["PASOKON_CHECK_MARKER"].encode("utf-8")
root = "/home/cua/.pasokon"
found = []
for base, dirs, files in os.walk(root):
    if base == root and "browser" in dirs:
        dirs.remove("browser")
    for name in files:
        path = os.path.join(base, name)
        try:
            if os.path.islink(path) or not os.path.isfile(path):
                continue
            with open(path, "rb") as handle:
                data = handle.read()
        except Exception:
            continue
        if marker in data:
            found.append(path)
print("\n".join(found))
sys.exit(1 if found else 0)
"#;
    let scan = raw
        .run(
            CuaCommand::new("python3")
                .arg("-c")
                .arg(scan)
                .env("PASOKON_CHECK_MARKER", MARKER)
                .timeout(Duration::from_secs(20)),
        )
        .await
        .expect("file scan");
    assert!(
        scan.success(),
        "marker password in files: {}",
        scan.stdout_str()
    );
    let lines = pasokon::daemon::log::capture_take();
    for line in lines {
        assert!(!line.contains(MARKER), "marker password in daemon log");
    }
    let logs = crate::tools::op(
        deploy.port,
        &deploy.operator,
        "GET",
        &format!("/v1/operator/spaces/{id}/logs"),
        json!(null),
    )
    .await;
    assert_eq!(logs.status, 200, "logs: {}", logs.text());
    assert!(
        !logs.text().contains(MARKER),
        "marker password in container logs"
    );
}
