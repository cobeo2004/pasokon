use super::support::{PRELUDE, run_python};

const LOGIN_HARNESS: &str = r##"
class FakeConn:
    def __init__(self, scripts=None, frame_error=None, world_error=None,
                 input_error=None):
        self.scripts = list(scripts or [])
        self.frame_error = frame_error
        self.world_error = world_error
        self.input_error = input_error
        self.methods = []
        self.all = []
        self.script_calls = []
        self.inputs = []
    def call(self, method, params=None, timeout=5.0):
        self.methods.append(method)
        self.all.append((method, params))
        if method == "Page.getFrameTree":
            if self.frame_error is not None:
                raise self.frame_error
            return {"frameTree": {"frame": {"id": "FRAME1"}}}
        if method == "Page.createIsolatedWorld":
            if self.world_error is not None:
                raise self.world_error
            return {"executionContextId": 9}
        if method == "Runtime.callFunctionOn":
            self.script_calls.append(params)
            item = self.scripts.pop(0)
            if isinstance(item, BaseException):
                raise item
            return item
        raise AssertionError("unexpected method " + method)
    def call_all(self, commands, timeout=5.0):
        for method, params in commands:
            self.methods.append(method)
            self.inputs.append((method, params))
        if self.input_error is not None:
            raise self.input_error
        return [{} for item in commands]
holder = {}
def fake_active_tab(req):
    return {"tabId": "A" * 32, "ws": "ws://x"}, None
def fake_run_tab(tab, work, timeout=5.0):
    try:
        return work(tab, holder["conn"])
    except CdpTimeout:
        return error("no_answer")
    except CdpClosed:
        return error("tab_gone")
    except CdpError:
        return error("backend")
def script_result(value):
    return {"result": {"value": value}}
def fill_req(**overrides):
    req = {
        "tool": "login_fill",
        "tabId": "A" * 32,
        "origin": "https://a.test",
        "usernameSelector": None,
        "passwordSelector": None,
        "codeSelector": None,
        "username": None,
        "password": None,
        "code": None,
        "submit": False,
    }
    req.update(overrides)
    return req
active_tab = fake_active_tab
run_tab = fake_run_tab
"##;

fn python(body: &str) -> String {
    let script = format!("{PRELUDE}\n{LOGIN_HARNESS}\n{body}");
    run_python(&script)
}

#[test]
fn helper_login_look_reports_origin_and_fields_and_checks_arguments() {
    let script = r##"
conn = FakeConn([script_result({
    "origin": "https://a.test",
    "username": True,
    "password": True,
    "code": False,
})])
holder["conn"] = conn
answer = login_look({
    "tool": "login_look",
    "usernameSelector": "#u",
    "passwordSelector": "#p",
    "codeSelector": "#c",
})
assert answer == {"ok": True, "result": {
    "tabId": "A" * 32,
    "origin": "https://a.test",
    "username": True,
    "password": True,
    "code": False,
}}, answer
assert conn.methods == [
    "Page.getFrameTree",
    "Page.createIsolatedWorld",
    "Runtime.callFunctionOn",
], conn.methods
assert conn.all[1][1] == {"frameId": "FRAME1", "worldName": "pasokon"}
params = conn.script_calls[0]
assert params["functionDeclaration"] == LOGIN_JS
assert params["executionContextId"] == 9
assert params["returnByValue"] is True
assert set(params) == {
    "functionDeclaration", "executionContextId", "arguments", "returnByValue",
}
values = [item["value"] for item in params["arguments"]]
assert values == ["look", None, "#u", "#p", "#c", None, None, None], values
"##;
    python(script);
}

#[test]
fn helper_login_look_opaque_origin_is_no_login() {
    let script = r##"
for value in [
    {"error": "no_login"},
    {"origin": "null", "username": False, "password": False, "code": False},
]:
    conn = FakeConn([script_result(value)])
    holder["conn"] = conn
    answer = login_look({"tool": "login_look"})
    assert answer == {"ok": False, "error": "no_login"}, answer
    assert len(conn.script_calls) == 1
"##;
    python(script);
}

#[test]
fn helper_login_find_errors_map_to_codes() {
    let script = r##"
codes = [
    "no_login", "ambiguous", "not_password", "page_changed",
    "other_origin", "no_element", "bad_selector", "not_text",
]
for code in codes:
    conn = FakeConn([script_result({"error": code})])
    holder["conn"] = conn
    looked = login_look({"tool": "login_look"})
    assert looked == {"ok": False, "error": code}, looked
    conn = FakeConn([script_result({"error": code})])
    holder["conn"] = conn
    filled = login_fill(fill_req(password="secret", submit=True))
    assert filled == {"ok": False, "error": code}, filled
    assert len(conn.script_calls) == 1, code
    assert "Runtime.callFunctionOn" in conn.methods
conn = FakeConn([script_result({"error": "something_else"})])
holder["conn"] = conn
assert login_look({"tool": "login_look"}) == {"ok": False, "error": "backend"}
"##;
    python(script);
}

#[test]
fn helper_login_fill_sends_secrets_only_in_arguments_and_checks_order() {
    let script = r##"
conn = FakeConn([script_result({"filled": ["username", "password", "code"]})])
holder["conn"] = conn
marker = "SECRET_MARKER_4f1a"
answer = login_fill(fill_req(
    usernameSelector="#u",
    passwordSelector="#p",
    codeSelector="#c",
    username="name@example.test",
    password=marker,
    code="123456",
))
assert answer == {"ok": True, "result": {
    "filled": ["username", "password", "code"],
    "submitted": False,
}}, answer
assert conn.methods == [
    "Page.getFrameTree",
    "Page.createIsolatedWorld",
    "Runtime.callFunctionOn",
], conn.methods
assert conn.all[1][1] == {"frameId": "FRAME1", "worldName": "pasokon"}
params = conn.script_calls[0]
assert params["functionDeclaration"] == LOGIN_JS
assert params["executionContextId"] == 9
assert params["returnByValue"] is True
assert set(params) == {
    "functionDeclaration", "executionContextId", "arguments", "returnByValue",
}
assert marker not in params["functionDeclaration"]
values = [item["value"] for item in params["arguments"]]
assert values == [
    "fill", "https://a.test", "#u", "#p", "#c",
    "name@example.test", marker, "123456",
], values
arguments = json.dumps(params["arguments"])
assert marker in arguments
"##;
    python(script);
}

#[test]
fn helper_login_fill_submits_form_in_second_call_and_can_stay_disabled() {
    let script = r##"
for submitted in [True, False]:
    conn = FakeConn([
        script_result({"filled": ["username", "password"]}),
        script_result({"submitted": submitted}),
    ])
    holder["conn"] = conn
    marker = "SECRET_MARKER_5b2c"
    answer = login_fill(fill_req(
        username="name@example.test",
        password=marker,
        submit=True,
    ))
    assert answer == {"ok": True, "result": {
        "filled": ["username", "password"],
        "submitted": submitted,
    }}, answer
    assert conn.methods == [
        "Page.getFrameTree",
        "Page.createIsolatedWorld",
        "Runtime.callFunctionOn",
        "Runtime.callFunctionOn",
    ], conn.methods
    first, second = conn.script_calls
    assert second["functionDeclaration"] == LOGIN_JS
    assert second["executionContextId"] == first["executionContextId"]
    assert second["returnByValue"] is True
    assert second["awaitPromise"] is True
    second_values = [item["value"] for item in second["arguments"]]
    assert second_values[0] == "submit"
    assert second_values[1] == "https://a.test"
    assert marker not in json.dumps(second["arguments"])
    assert marker not in second["functionDeclaration"]
# A fill that names no tab is never done in one of our own choosing.
conn = FakeConn([])
holder["conn"] = conn
answer = login_fill(fill_req(tabId=None, password="secret"))
assert answer == {"ok": False, "error": "tab_gone"}, answer
assert conn.methods == [], conn.methods
# No submit keeps one script call and no awaitPromise.
conn = FakeConn([script_result({"filled": ["username"]})])
holder["conn"] = conn
answer = login_fill(fill_req(username="name", submit=False))
assert answer == {"ok": True, "result": {
    "filled": ["username"], "submitted": False,
}}, answer
assert len(conn.script_calls) == 1
assert "awaitPromise" not in conn.script_calls[0]
# Nothing filled is no_login even with submit true, and nothing is submitted.
conn = FakeConn([script_result({"error": "no_login"})])
holder["conn"] = conn
answer = login_fill(fill_req(username="name", submit=True))
assert answer == {"ok": False, "error": "no_login"}, answer
assert len(conn.script_calls) == 1
"##;
    python(script);
}

#[test]
fn helper_login_fill_no_form_checks_focus_then_presses_enter() {
    let script = r##"
conn = FakeConn([
    script_result({"filled": ["username"]}),
    script_result({"ready": True}),
])
holder["conn"] = conn
answer = login_fill(fill_req(username="name", submit=True))
assert answer == {"ok": True, "result": {
    "filled": ["username"], "submitted": True,
}}, answer
assert conn.methods == [
    "Page.getFrameTree",
    "Page.createIsolatedWorld",
    "Runtime.callFunctionOn",
    "Runtime.callFunctionOn",
    "Input.dispatchKeyEvent",
    "Input.dispatchKeyEvent",
], conn.methods
assert len(conn.inputs) == 2
down_method, down = conn.inputs[0]
up_method, up = conn.inputs[1]
assert down_method == up_method == "Input.dispatchKeyEvent"
assert down["type"] == "keyDown"
assert down["key"] == "Enter" and down["code"] == "Enter"
assert down["windowsVirtualKeyCode"] == 13
assert down["nativeVirtualKeyCode"] == 13
assert down["text"] == "\r"
assert up["type"] == "keyUp"
assert "text" not in up
# The page going away while Enter is pressed is still success.
for failure in [CdpClosed(), CdpError()]:
    conn = FakeConn([
        script_result({"filled": ["username"]}),
        script_result({"ready": True}),
    ], input_error=failure)
    holder["conn"] = conn
    answer = login_fill(fill_req(username="name", submit=True))
    assert answer == {"ok": True, "result": {
        "filled": ["username"], "submitted": True,
    }}, answer
# Lost focus means no Enter and submitted false.
conn = FakeConn([
    script_result({"filled": ["username"]}),
    script_result({"submitted": False}),
])
holder["conn"] = conn
answer = login_fill(fill_req(username="name", submit=True))
assert answer == {"ok": True, "result": {
    "filled": ["username"], "submitted": False,
}}, answer
assert conn.inputs == []
# A timeout while pressing Enter is no_answer.
conn = FakeConn([
    script_result({"filled": ["username"]}),
    script_result({"ready": True}),
], input_error=CdpTimeout())
holder["conn"] = conn
answer = login_fill(fill_req(username="name", submit=True))
assert answer == {"ok": False, "error": "no_answer"}, answer
"##;
    python(script);
}

#[test]
fn helper_login_lost_context_is_page_changed_before_the_submit_and_success_at_it() {
    let script = r##"
# First script loses its context: page_changed, no second call.
conn = FakeConn([CdpError()])
holder["conn"] = conn
answer = login_look({"tool": "login_look"})
assert answer == {"ok": False, "error": "page_changed"}, answer
assert conn.methods == [
    "Page.getFrameTree", "Page.createIsolatedWorld", "Runtime.callFunctionOn",
], conn.methods
assert len(conn.script_calls) == 1
conn = FakeConn([CdpError()])
holder["conn"] = conn
answer = login_fill(fill_req(password="secret", submit=True))
assert answer == {"ok": False, "error": "page_changed"}, answer
assert len(conn.script_calls) == 1
# The page going away, or closing its tab, as the form is sent is success.
for failure in [CdpError(), CdpClosed()]:
    conn = FakeConn([script_result({"filled": ["password"]}), failure])
    holder["conn"] = conn
    answer = login_fill(fill_req(password="secret", submit=True))
    assert answer == {"ok": True, "result": {
        "filled": ["password"], "submitted": True,
    }}, answer
    assert conn.methods == [
        "Page.getFrameTree",
        "Page.createIsolatedWorld",
        "Runtime.callFunctionOn",
        "Runtime.callFunctionOn",
    ], conn.methods
# No answer to it is no answer: nothing says that the form went.
conn = FakeConn([script_result({"filled": ["password"]}), CdpTimeout()])
holder["conn"] = conn
answer = login_fill(fill_req(password="secret", submit=True))
assert answer == {"ok": False, "error": "no_answer"}, answer
# The setup calls before a script keep the existing error mapping.
conn = FakeConn([], frame_error=CdpError())
holder["conn"] = conn
assert login_look({"tool": "login_look"}) == {"ok": False, "error": "backend"}
assert conn.methods == ["Page.getFrameTree"]
conn = FakeConn([], world_error=CdpError())
holder["conn"] = conn
assert login_look({"tool": "login_look"}) == {"ok": False, "error": "backend"}
assert conn.methods == ["Page.getFrameTree", "Page.createIsolatedWorld"]
conn = FakeConn([], frame_error=CdpTimeout())
holder["conn"] = conn
assert login_look({"tool": "login_look"}) == {"ok": False, "error": "no_answer"}
conn = FakeConn([CdpClosed()])
holder["conn"] = conn
assert login_look({"tool": "login_look"}) == {"ok": False, "error": "tab_gone"}
"##;
    python(script);
}

#[test]
fn helper_login_exception_details_marker_never_comes_out() {
    let script = r##"
marker = "EXCEPTION_MARKER_9c7e"
conn = FakeConn([{
    "exceptionDetails": {
        "text": "Uncaught " + marker,
        "exception": {"description": marker},
    },
    "result": {"value": {"origin": marker, "password": marker}},
}])
holder["conn"] = conn
answer = login_fill(fill_req(password=marker, submit=False))
assert answer == {"ok": False, "error": "backend"}, answer
assert marker not in json.dumps(answer)
assert len(conn.script_calls) == 1
print("done")
"##;
    let output = python(script);
    assert!(!output.contains("EXCEPTION_MARKER_9c7e"), "{output}");
}

#[test]
fn helper_login_bad_script_values_and_selectors_stay_safe() {
    let script = r##"
for body in [
    [{"result": {"value": "not a dict"}}],
    [{"result": {}}],
    [{}],
    [script_result({"origin": "https://a.test"})],
    [script_result({"origin": 7, "username": True, "password": True, "code": True})],
    [script_result({"origin": "https://a.test", "username": 1,
                    "password": False, "code": False})],
]:
    conn = FakeConn(body)
    holder["conn"] = conn
    assert login_look({"tool": "login_look"}) == {
        "ok": False, "error": "backend",
    }
conn = FakeConn([script_result({"filled": ["other"]})])
holder["conn"] = conn
assert login_fill(fill_req(password="secret")) == {
    "ok": False, "error": "backend",
}
conn = FakeConn([script_result({"filled": "password"})])
holder["conn"] = conn
assert login_fill(fill_req(password="secret")) == {
    "ok": False, "error": "backend",
}
"##;
    python(script);
}
