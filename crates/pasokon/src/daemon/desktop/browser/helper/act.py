import json

MAX_VALUE_BYTES = 64 * 1024
# After a scroll, input goes to the old picture until the next one is shown.
SETTLE_JS = (
    "new Promise((done) => { setTimeout(done, 300); "
    "requestAnimationFrame(() => requestAnimationFrame(done)); })"
)


def _exception_text(details):
    exc = details.get("exception")
    if isinstance(exc, dict):
        desc = exc.get("description")
        if isinstance(desc, str) and desc:
            return desc[:500]
        value = exc.get("value")
        if isinstance(value, str):
            return value[:500]
        if value is not None:
            try:
                return json.dumps(value, ensure_ascii=False)[:500]
            except Exception:
                pass
    text = details.get("text")
    if isinstance(text, str) and text:
        return text[:500]
    return "Script error"


def click_page(req):
    tab, problem = active_tab(req)
    if problem is not None:
        return problem

    def work(_tab, conn):
        conn.call("Page.bringToFront", {}, 5.0)
        selector = req.get("selector")
        if selector is not None:
            literal = json.dumps(selector, ensure_ascii=True)
            expression = "(" + CLICK_JS + ")(" + literal + ")"
            problem = js_error(eval_js(conn, expression, 5.0))
            if problem is not None:
                return problem
            conn.call("Runtime.evaluate", {
                "expression": SETTLE_JS,
                "awaitPromise": True,
            }, 5.0)
            value = eval_js(conn, expression, 5.0)
            problem = js_error(value)
            if problem is not None:
                return problem
            x = value.get("x")
            y = value.get("y")
            if not isinstance(x, (int, float)):
                return error("backend")
            if not isinstance(y, (int, float)):
                return error("backend")
        else:
            x = req.get("x")
            y = req.get("y")
            if not isinstance(x, (int, float)):
                return error("bad_request")
            if not isinstance(y, (int, float)):
                return error("bad_request")
        button = req.get("button", "left")
        masks = {"left": 1, "right": 2, "middle": 4}
        if button not in masks:
            return error("bad_request")
        count = req.get("count", 1)
        events = []
        for index in range(1, count + 1):
            common = {
                "x": x,
                "y": y,
                "button": button,
                "clickCount": index,
            }
            press = dict(
                common,
                type="mousePressed",
                buttons=masks[button],
            )
            release = dict(
                common,
                type="mouseReleased",
                buttons=0,
            )
            events.append(("Input.dispatchMouseEvent", press))
            events.append(("Input.dispatchMouseEvent", release))
        conn.call_all(events, 5.0)
        return ok({"x": float(x), "y": float(y)})

    return run_tab(tab, work)


def type_page(req):
    tab, problem = active_tab(req)
    if problem is not None:
        return problem

    def work(_tab, conn):
        selector = req.get("selector")
        clear = bool(req.get("clear"))
        if selector is not None or clear:
            selector_lit = json.dumps(selector, ensure_ascii=True)
            clear_lit = "true" if clear else "false"
            expression = "(" + TYPE_JS + ")(" + selector_lit + ", " + clear_lit + ")"
            problem = js_error(eval_js(conn, expression, 5.0))
            if problem is not None:
                return problem
        conn.call("Input.insertText", {"text": req.get("text", "")}, 5.0)
        if req.get("submit"):
            down = {
                "type": "keyDown",
                "key": "Enter",
                "code": "Enter",
                "windowsVirtualKeyCode": 13,
                "nativeVirtualKeyCode": 13,
                "text": "\r",
            }
            up = {
                "type": "keyUp",
                "key": "Enter",
                "code": "Enter",
                "windowsVirtualKeyCode": 13,
                "nativeVirtualKeyCode": 13,
            }
            conn.call_all([
                ("Input.dispatchKeyEvent", down),
                ("Input.dispatchKeyEvent", up),
            ], 5.0)
        return ok({})

    return run_tab(tab, work)


def eval_page(req):
    tab, problem = active_tab(req)
    if problem is not None:
        return problem

    def work(_tab, conn):
        params = {
            "expression": req.get("script", ""),
            "awaitPromise": True,
            "returnByValue": True,
        }
        result = conn.call("Runtime.evaluate", params, 10.0)
        if result.get("exceptionDetails"):
            message = _exception_text(result["exceptionDetails"])
            return ok({"error": message})
        inner = result.get("result")
        if not isinstance(inner, dict):
            inner = {}
        value = inner["value"] if "value" in inner else None
        encoded = json.dumps(
            value,
            ensure_ascii=False,
            separators=(",", ":"),
        ).encode("utf-8")
        if len(encoded) > MAX_VALUE_BYTES:
            return error("value_too_large")
        return ok({"value": value})

    return run_tab(tab, work)
