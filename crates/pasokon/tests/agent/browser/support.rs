use std::io::Write as _;
use std::process::Stdio;

use pasokon_core::SpaceId;
use serde_json::{Value, json};

use crate::http;
use crate::support::browser;
use crate::support::{agent, assert_json, error_body};

pub use crate::support::{Harness, start};

pub const CHROME: &str = include_str!("../../../src/daemon/desktop/browser/helper/chrome.py");
pub const CDP: &str = include_str!("../../../src/daemon/desktop/browser/helper/cdp.py");
pub const OPEN: &str = include_str!("../../../src/daemon/desktop/browser/helper/open.py");
pub const STATE: &str = include_str!("../../../src/daemon/desktop/browser/helper/state.py");
pub const ACT: &str = include_str!("../../../src/daemon/desktop/browser/helper/act.py");
pub const LOGIN: &str = include_str!("../../../src/daemon/desktop/browser/helper/login.py");
pub const MAIN: &str = include_str!("../../../src/daemon/desktop/browser/helper/main.py");
pub const JS_STATE: &str = include_str!("../../../src/daemon/desktop/browser/helper/js/state.js");
pub const JS_CLICK: &str = include_str!("../../../src/daemon/desktop/browser/helper/js/click.js");
pub const JS_TYPE: &str = include_str!("../../../src/daemon/desktop/browser/helper/js/type.js");
pub const JS_LOGIN_FIND: &str =
    include_str!("../../../src/daemon/desktop/browser/helper/js/login_find.js");
pub const JS_LOGIN: &str = include_str!("../../../src/daemon/desktop/browser/helper/js/login.js");

pub const PRELUDE: &str = r#"
import sys
source = sys.stdin.read()
source = source.rsplit("\nmain()", 1)[0]
exec(source, globals())
"#;

pub fn program() -> String {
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

pub fn run_python(script: &str) -> String {
    let mut child = std::process::Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn python3");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(program().as_bytes())
        .expect("write helper program");
    let output = child.wait_with_output().expect("wait python3");
    assert!(
        output.status.success(),
        "python failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub const INVALID: &str = "The request is not valid.";
pub const NO_PAGE: &str = "The page could not be opened.";
pub const NO_ELEMENT: &str = "There is no such element on the page.";
pub const TAB_GONE: &str = "That tab is not open any more.";
pub const COVERED: &str = "Something covers that element.";
pub const NO_ANSWER: &str = "The page does not answer. It may show a dialog: take a screenshot.";
pub const NOT_TEXT: &str = "That element does not take text.";
pub const NO_PAGE_OPEN: &str = "No page is open. Use browser_open first.";
pub const FAILED: &str = "The desktop could not do that.";
pub const MISSING: &str = "0000000000000000";
pub const TAB: &str = "0123456789ABCDEF0123456789ABCDEF";
pub const TAB2: &str = "FEDCBA9876543210FEDCBA9876543210";
pub const MAX_ANSWER: usize = 8 * 1024 * 1024;

pub fn ok_answer(result: Value) -> Value {
    json!({"ok": true, "result": result})
}

pub fn open_answer(url: &str, title: &str) -> Value {
    ok_answer(json!({
        "tabId": TAB,
        "url": url,
        "title": title,
        "loading": false
    }))
}

pub async fn tool(harness: &Harness, id: SpaceId, name: &str, args: Value) -> http::Response {
    harness.tool_id(name, id, args).await
}

pub async fn call_answer(
    harness: &Harness,
    id: SpaceId,
    name: &str,
    args: Value,
    answer: Value,
) -> http::Response {
    browser::answers(harness, vec![answer]);
    tool(harness, id, name, args).await
}

pub async fn missing(harness: &Harness, name: &str, args: Value) {
    let response = harness
        .tool(name, json!({"id": MISSING}), agent("a", "A"), args)
        .await;
    assert_json(
        &response,
        404,
        &error_body("space_not_found", "Space not found."),
    );
}

pub async fn invalid(harness: &Harness, id: SpaceId, name: &str, args: Value) {
    let response = harness
        .tool(name, json!({"id": id.to_string()}), agent("a", "A"), args)
        .await;
    assert_json(&response, 400, &error_body("invalid_input", INVALID));
}
