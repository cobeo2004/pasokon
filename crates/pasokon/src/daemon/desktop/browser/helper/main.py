import json
import sys

MAX_NAME_CHARS = 200
MAX_VALUE_CHARS = 1000
MAX_TITLE_CHARS = 500
MAX_URL_CHARS = 8192


def clean_text(text):
    return text.encode("utf-16", "surrogatepass").decode("utf-16", "replace")


def clean_data(value):
    if isinstance(value, str):
        return clean_text(value)
    if isinstance(value, list):
        return [clean_data(item) for item in value]
    if isinstance(value, dict):
        return {
            clean_data(key): clean_data(item)
            for key, item in value.items()
        }
    return value


def truncate_chars(text, limit):
    if len(text) <= limit:
        return text, False
    return text[:limit], True


def ok(result):
    return {"ok": True, "result": result}


def error(code):
    return {"ok": False, "error": code}


def eval_js(conn, expression, timeout=5.0):
    params = {
        "expression": expression,
        "returnByValue": True,
    }
    result = conn.call("Runtime.evaluate", params, timeout)
    if result.get("exceptionDetails"):
        raise CdpError()
    inner = result.get("result")
    if not isinstance(inner, dict):
        return None
    return inner.get("value")


def js_error(value):
    if not isinstance(value, dict):
        return error("backend")
    code = value.get("error")
    if code is None:
        return None
    if code in ("bad_selector", "no_element", "covered", "not_text"):
        return error(code)
    return error("backend")


def run_tab(tab, work, timeout=5.0):
    conn = None
    try:
        conn = Cdp(tab["ws"], timeout)
        return work(tab, conn)
    except CdpTimeout:
        return error("no_answer")
    except CdpClosed:
        return error("tab_gone")
    except CdpError:
        return error("backend")
    finally:
        if conn is not None:
            conn.close()


def active_tab(req):
    try:
        port = find_port(wait=5.0)
    except CdpTimeout:
        return None, error("no_answer")
    if port is None:
        return None, error("no_page_open")
    tabs = list_tabs(port)
    if tabs is None:
        return None, error("no_answer")
    tab_id = req.get("tabId")
    if tab_id is None:
        if not tabs:
            return None, error("tab_gone")
        return tabs[0], None
    for tab in tabs:
        if tab["tabId"] == tab_id:
            return tab, None
    return None, error("tab_gone")


def send(answer):
    try:
        payload = clean_data(answer)
        text = json.dumps(
            payload,
            ensure_ascii=True,
            separators=(",", ":"),
        )
        sys.stdout.write(text)
        sys.stdout.flush()
    except Exception:
        pass


def main():
    try:
        request = json.loads(sys.stdin.buffer.read().decode("utf-8"))
        if not isinstance(request, dict):
            send({"ok": False, "error": "bad_request"})
            return
        tool = request.get("tool")
        if tool == "open":
            answer = open_page(request)
        elif tool == "state":
            answer = state_page(request)
        elif tool == "click":
            answer = click_page(request)
        elif tool == "type":
            answer = type_page(request)
        elif tool == "eval":
            answer = eval_page(request)
        elif tool == "login_look":
            answer = login_look(request)
        elif tool == "login_fill":
            answer = login_fill(request)
        else:
            answer = {"ok": False, "error": "bad_request"}
        send(answer)
    except Exception:
        send({"ok": False, "error": "backend"})


main()
