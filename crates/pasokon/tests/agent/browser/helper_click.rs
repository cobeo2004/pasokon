use super::support::{PRELUDE, run_python};

#[test]
fn helper_click_waits_for_settle_between_measurements() {
    let script = format!(
        r##"{PRELUDE}
class FakeConn:
    def __init__(self):
        self.events = []
    def call(self, method, params=None, timeout=5.0):
        if method == "Page.bringToFront":
            return {{}}
        if method == "Runtime.evaluate":
            expression = params.get("expression")
            if expression == SETTLE_JS:
                self.events.append(("settle", params))
                return {{}}
            self.events.append(("eval", params))
            return {{
                "result": {{
                    "value": {{"ok": True, "x": 10.0, "y": 20.0}}
                }}
            }}
        raise AssertionError(method)
    def call_all(self, commands, timeout=5.0):
        self.events.append(("all", commands))
        return [{{}} for item in commands]
holder = {{}}
def fake_active_tab(req):
    return {{"tabId": "A" * 32, "ws": "ws://x"}}, None
def fake_run_tab(tab, work, timeout=5.0):
    conn = FakeConn()
    holder["conn"] = conn
    return work(tab, conn)
active_tab = fake_active_tab
run_tab = fake_run_tab
answer = click_page({{
    "tool": "click",
    "selector": "#x",
    "x": None,
    "y": None,
    "count": 1,
    "button": "left",
}})
assert answer["ok"] is True
events = holder["conn"].events
assert [kind for kind, _ in events] == [
    "eval",
    "settle",
    "eval",
    "all",
], events
assert events[1][1].get("awaitPromise") is True
assert events[1][1].get("expression") == SETTLE_JS
assert "document.querySelector" in events[0][1].get("expression")
assert len(events[3][1]) == 2
"##
    );
    run_python(&script);
}
