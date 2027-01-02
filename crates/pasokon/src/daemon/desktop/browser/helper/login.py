LOGIN_TIMEOUT = 5.0
LOGIN_ERRORS = (
    "no_login",
    "ambiguous",
    "not_password",
    "page_changed",
    "other_origin",
    "no_element",
    "bad_selector",
    "not_text",
)


def login_error(value):
    if not isinstance(value, dict):
        return error("backend")
    code = value.get("error")
    if code is None:
        return None
    if isinstance(code, str) and code in LOGIN_ERRORS:
        return error(code)
    return error("backend")


def open_context(conn):
    tree = conn.call("Page.getFrameTree", {}, LOGIN_TIMEOUT)
    if not isinstance(tree, dict):
        return None
    frame_tree = tree.get("frameTree")
    frame = frame_tree.get("frame") if isinstance(frame_tree, dict) else None
    frame_id = frame.get("id") if isinstance(frame, dict) else None
    if not isinstance(frame_id, str) or not frame_id:
        return None
    world = conn.call("Page.createIsolatedWorld", {
        "frameId": frame_id,
        "worldName": "pasokon",
    }, LOGIN_TIMEOUT)
    if not isinstance(world, dict):
        return None
    context_id = world.get("executionContextId")
    if not isinstance(context_id, int) or isinstance(context_id, bool):
        return None
    return context_id


def make_context(conn):
    try:
        context_id = open_context(conn)
    except CdpTimeout:
        raise
    except CdpClosed:
        raise
    except CdpError:
        return None, error("backend")
    if context_id is None:
        return None, error("backend")
    return context_id, None


def call_login(conn, context_id, args, timeout=LOGIN_TIMEOUT, await_promise=False):
    params = {
        "functionDeclaration": LOGIN_JS,
        "executionContextId": context_id,
        "arguments": [{"value": item} for item in args],
        "returnByValue": True,
    }
    if await_promise:
        params["awaitPromise"] = True
    result = conn.call("Runtime.callFunctionOn", params, timeout)
    if not isinstance(result, dict) or "exceptionDetails" in result:
        return None, error("backend")
    inner = result.get("result")
    if not isinstance(inner, dict):
        return None, error("backend")
    value = inner.get("value")
    if not isinstance(value, dict):
        return None, error("backend")
    return value, None


def run_login_script(conn, context_id, args):
    try:
        return call_login(conn, context_id, args)
    except CdpTimeout:
        raise
    except CdpClosed:
        raise
    except CdpError:
        return None, error("page_changed")


def login_look(req):
    tab, problem = active_tab(req)
    if problem is not None:
        return problem

    def work(_tab, conn):
        context_id, problem = make_context(conn)
        if problem is not None:
            return problem
        args = [
            "look",
            None,
            req.get("usernameSelector"),
            req.get("passwordSelector"),
            req.get("codeSelector"),
            None,
            None,
            None,
        ]
        value, problem = run_login_script(conn, context_id, args)
        if problem is not None:
            return problem
        problem = login_error(value)
        if problem is not None:
            return problem
        origin = value.get("origin")
        if origin == "null":
            return error("no_login")
        if not isinstance(origin, str):
            return error("backend")
        username = value.get("username")
        password = value.get("password")
        code = value.get("code")
        ok_bools = (
            isinstance(username, bool)
            and isinstance(password, bool)
            and isinstance(code, bool)
        )
        if not ok_bools:
            return error("backend")
        return ok({
            "tabId": tab["tabId"],
            "origin": origin,
            "username": username,
            "password": password,
            "code": code,
        })

    return run_tab(tab, work)


def login_fill(req):
    # Never a tab of our own choosing: what is filled was allowed for one.
    if not req.get("tabId"):
        return error("tab_gone")
    tab, problem = active_tab(req)
    if problem is not None:
        return problem

    def work(_tab, conn):
        context_id, problem = make_context(conn)
        if problem is not None:
            return problem
        origin = req.get("origin")
        selectors = [
            req.get("usernameSelector"),
            req.get("passwordSelector"),
            req.get("codeSelector"),
        ]
        values = [
            req.get("username"),
            req.get("password"),
            req.get("code"),
        ]
        args = ["fill", origin] + selectors + values
        value, problem = run_login_script(conn, context_id, args)
        if problem is not None:
            return problem
        problem = login_error(value)
        if problem is not None:
            return problem
        filled = value.get("filled")
        names = ("username", "password", "code")
        if not isinstance(filled, list) or not all(
            isinstance(name, str) and name in names for name in filled
        ):
            return error("backend")
        if not req.get("submit") or not filled:
            return ok({"filled": filled, "submitted": False})
        submit_args = [
            "submit",
            origin,
            None,
            None,
            None,
            None,
            None,
            None,
        ]
        try:
            value, problem = call_login(
                conn, context_id, submit_args, await_promise=True,
            )
        except CdpTimeout:
            raise
        except CdpError:
            # The page went on, or its window closed: it took what was filled.
            return ok({"filled": filled, "submitted": True})
        if problem is not None:
            return problem
        problem = login_error(value)
        if problem is not None:
            return problem
        if value.get("ready") is True:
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
            try:
                conn.call_all([
                    ("Input.dispatchKeyEvent", down),
                    ("Input.dispatchKeyEvent", up),
                ], LOGIN_TIMEOUT)
            except CdpTimeout:
                raise
            except CdpError:
                pass
            return ok({"filled": filled, "submitted": True})
        submitted = value.get("submitted")
        if not isinstance(submitted, bool):
            return error("backend")
        return ok({"filled": filled, "submitted": submitted})

    return run_tab(tab, work)
