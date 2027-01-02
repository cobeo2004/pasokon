use super::support::{
    ACT, CDP, CHROME, JS_CLICK, JS_LOGIN, JS_LOGIN_FIND, JS_STATE, JS_TYPE, LOGIN, MAIN, OPEN,
    PRELUDE, STATE, run_python,
};

#[test]
fn helper_scripts_have_no_triple_quotes_and_fit_style() {
    for source in [JS_STATE, JS_CLICK, JS_TYPE, JS_LOGIN_FIND, JS_LOGIN] {
        assert!(!source.contains("\"\"\""), "script contains triple quotes");
    }
    let sources = [
        ("chrome.py", CHROME),
        ("cdp.py", CDP),
        ("open.py", OPEN),
        ("state.py", STATE),
        ("act.py", ACT),
        ("login.py", LOGIN),
        ("main.py", MAIN),
        ("state.js", JS_STATE),
        ("click.js", JS_CLICK),
        ("type.js", JS_TYPE),
        ("login_find.js", JS_LOGIN_FIND),
        ("login.js", JS_LOGIN),
    ];
    for (name, source) in sources {
        let lines = source.lines().collect::<Vec<_>>();
        assert!(lines.len() < 250, "{name} has {} lines", lines.len());
        for line in lines {
            assert!(
                line.chars().count() <= 120,
                "{name} line is too long: {line}"
            );
        }
    }
}

#[test]
fn helper_cleans_lone_surrogates_and_truncates_state_strings() {
    let script = format!(
        r##"{PRELUDE}
text = clean_text("a\ud83d b")
assert text == "a\ufffd b", repr(text)
assert clean_text("a\ud83d\ude00b") == "a\U0001f600b"
data = clean_data({{"x": ["\ud83d", "\udc00"]}})
assert data["x"][0] == "\ufffd" and data["x"][1] == "\ufffd"
assert truncate_chars("abcd", 2) == ("ab", True)
assert truncate_chars("ab", 2) == ("ab", False)
def fake_find_port(wait=0.0):
    return 9222
def fake_list_tabs(port):
    return [{{
        "tabId": "A" * 32,
        "title": "T" * 600,
        "url": "U" * 9000,
        "ws": "ws://x",
    }}]
def fake_run_tab(tab, work, timeout=5.0):
    return work(tab, object())
def fake_eval_js(conn, expr, timeout=5.0):
    return {{
        "url": "U" * 9000,
        "title": "T" * 600,
        "loading": False,
        "text": "x",
        "elements": [{{
            "selector": "#a",
            "role": "textbox",
            "name": "N" * 250,
            "value": "V" * 1500,
            "x": 1.0,
            "y": 2.0,
            "width": 3.0,
            "height": 4.0,
        }}],
        "truncated": False,
    }}
find_port = fake_find_port
list_tabs = fake_list_tabs
run_tab = fake_run_tab
eval_js = fake_eval_js
answer = state_page({{"tool": "state"}})
assert answer["ok"] is True
result = answer["result"]
assert result["tabs"][0]["title"] == "T" * 500
assert len(result["tabs"][0]["url"]) == 8192
page = result["page"]
assert page["title"] == "T" * 500
assert len(page["url"]) == 8192
element = page["elements"][0]
assert element["name"] == "N" * 200
assert element["value"] == "V" * 1000
assert page["truncated"] is True
"##
    );
    run_python(&script);
}

#[test]
fn helper_cleanup_treats_a_live_non_chromium_pid_as_stale() {
    let script = format!(
        r##"{PRELUDE}
import os
import tempfile
base = tempfile.mkdtemp()
profile = os.path.join(base, "browser")
os.makedirs(profile)
PROFILE = profile
PORT_FILE = profile + "/DevToolsActivePort"
LOCK_FILE = profile + "/.pasokon-lock"
lock_path = profile + "/SingletonLock"
os.symlink("host-%d" % os.getpid(), lock_path)
open(PORT_FILE, "w").write("1\n/devtools/browser/stale\n")
assert _cleanup() is True
assert not os.path.lexists(lock_path)
assert not os.path.exists(PORT_FILE)
os.symlink("host-%d" % os.getpid(), lock_path)
open(PORT_FILE, "w").write("1\n/devtools/browser/stale\n")
_is_our_chromium = lambda pid: True
assert _cleanup() is False
assert os.path.lexists(lock_path)
assert os.path.exists(PORT_FILE)
"##
    );
    run_python(&script);
}
