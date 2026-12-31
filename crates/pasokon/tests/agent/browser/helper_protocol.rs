use super::support::{PRELUDE, run_python};

#[test]
fn helper_find_port_checks_path_waits_and_state_reports_no_answer() {
    let script = format!(
        r##"{PRELUDE}
import time
def fake_port_file():
    return (9222, "/devtools/browser/mine")
def fake_version(port):
    return {{
        "webSocketDebuggerUrl":
            "ws://127.0.0.1:9222/devtools/browser/other"
    }}
_our_chromium_alive = lambda: True
_port_file = fake_port_file
_version = fake_version
try:
    find_port(wait=0.0)
    raise AssertionError("foreign websocket path accepted")
except CdpTimeout:
    pass
_version = lambda port: {{
    "webSocketDebuggerUrl":
        "ws://127.0.0.1:9222/devtools/browser/mine"
}}
assert find_port(wait=0.0) == 9222
_port_file = lambda: None
_version = lambda port: None
_our_chromium_alive = lambda: True
started = time.monotonic()
try:
    find_port(wait=0.02)
    raise AssertionError("busy browser reported missing")
except CdpTimeout:
    pass
assert time.monotonic() - started >= 0.015
_our_chromium_alive = lambda: False
assert find_port(wait=0.02) is None
def raise_timeout(wait=0.0):
    raise CdpTimeout()
find_port = raise_timeout
assert state_page({{"tool": "state"}}) == {{
    "ok": False,
    "error": "no_answer",
}}
find_port = lambda wait=0.0: 9222
list_tabs = lambda port: None
assert state_page({{"tool": "state"}}) == {{
    "ok": False,
    "error": "no_answer",
}}
find_port = lambda wait=0.0: None
assert state_page({{"tool": "state"}}) == {{
    "ok": True,
    "result": {{"tabs": [], "page": None}},
}}
"##
    );
    run_python(&script);
}

#[test]
fn helper_call_all_writes_once_and_click_count_expands() {
    let script = format!(
        r##"{PRELUDE}
class FakeSock:
    def __init__(self):
        self.calls = []
        self.incoming = bytearray()
    def settimeout(self, value):
        pass
    def sendall(self, data):
        self.calls.append(bytes(data))
    def recv(self, count):
        if not self.incoming:
            return b""
        chunk = bytes(self.incoming[:count])
        del self.incoming[:count]
        return chunk
def frame(text):
    data = text.encode("utf-8")
    return bytes([0x81, len(data)]) + data
conn = object.__new__(Cdp)
conn.raw = bytearray()
conn.next_id = 1
conn.sock = FakeSock()
for index in range(1, 5):
    text = '{{"id":%d,"result":{{"n":%d}}}}' % (index, index)
    conn.sock.incoming.extend(frame(text))
results = conn.call_all([
    ("A", {{}}),
    ("B", {{}}),
    ("C", {{}}),
    ("D", {{}}),
], 1.0)
assert [item["n"] for item in results] == [1, 2, 3, 4]
assert len(conn.sock.calls) == 1
class FakeConn:
    def __init__(self):
        self.all = []
    def call(self, method, params=None, timeout=5.0):
        if method == "Runtime.evaluate":
            return {{
                "result": {{
                    "value": {{"ok": True, "x": 10.0, "y": 20.0}}
                }}
            }}
        return {{}}
    def call_all(self, commands, timeout=5.0):
        self.all.append(commands)
        return [{{}} for item in commands]
holder = {{}}
def fake_active_tab(req):
    return {{"tabId": "A" * 32, "ws": "ws://x"}}, None
def fake_run_tab(tab, work, timeout=5.0):
    fake = FakeConn()
    holder["conn"] = fake
    return work(tab, fake)
active_tab = fake_active_tab
run_tab = fake_run_tab
for count, expected in [
    (2, [1, 1, 2, 2]),
    (3, [1, 1, 2, 2, 3, 3]),
]:
    holder.clear()
    answer = click_page({{
        "tool": "click",
        "selector": "#x",
        "x": None,
        "y": None,
        "count": count,
        "button": "left",
    }})
    assert answer["ok"] is True
    commands = holder["conn"].all[0]
    assert [params["clickCount"] for _, params in commands] == expected
    kinds = [params["type"] for _, params in commands]
    assert kinds == ["mousePressed", "mouseReleased"] * count
"##
    );
    run_python(&script);
}

#[test]
fn helper_ensure_browser_waits_for_alive_browser_and_never_starts_second() {
    let script = format!(
        r##"{PRELUDE}
import os
import subprocess
import tempfile
import time
base = tempfile.mkdtemp()
profile = os.path.join(base, "browser")
os.makedirs(profile)
PROFILE = profile
PORT_FILE = profile + "/DevToolsActivePort"
LOCK_FILE = profile + "/.pasokon-lock"
def no_popen(*args, **kwargs):
    raise AssertionError("started a second browser")
subprocess.Popen = no_popen
started = time.monotonic()
def later_port_file():
    if time.monotonic() - started < 2.0:
        return None
    return (9222, "/devtools/browser/alive")
def later_version(port):
    if time.monotonic() - started < 2.0:
        return None
    return {{
        "webSocketDebuggerUrl":
            "ws://127.0.0.1:9222/devtools/browser/alive"
    }}
_port_file = later_port_file
_version = later_version
_our_chromium_alive = lambda: True
port = ensure_browser()
assert port == 9222, port
assert time.monotonic() - started >= 1.9
started = time.monotonic()
_port_file = lambda: None
_version = lambda port: None
answer = open_page({{"tool": "open", "url": "about:blank"}})
assert answer == {{"ok": False, "error": "no_answer"}}, answer
elapsed = time.monotonic() - started
assert elapsed >= 4.8, elapsed
assert elapsed < 8.0, elapsed
"##
    );
    run_python(&script);
}
