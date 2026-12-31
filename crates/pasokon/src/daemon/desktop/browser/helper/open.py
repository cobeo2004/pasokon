import json
import time


def open_page(req):
    try:
        port = ensure_browser()
    except CdpTimeout:
        return error("no_answer")
    if port is None:
        return error("backend")
    deadline = time.monotonic() + 10.0
    if req.get("newTab"):
        tab = new_tab(port)
        if tab is None:
            return error("no_page")
    else:
        tabs = list_tabs(port)
        if tabs is None:
            return error("no_answer")
        if tabs:
            tab = tabs[0]
        else:
            tab = new_tab(port)
            if tab is None:
                return error("no_page")
    conn = None
    try:
        conn = Cdp(tab["ws"], 5.0)
        try:
            remaining = max(0.05, deadline - time.monotonic())
            try:
                conn.call("Page.bringToFront", {}, min(remaining, 5.0))
            except CdpTimeout:
                return error("no_answer")
            remaining = max(0.05, deadline - time.monotonic())
            nav = conn.call("Page.navigate", {"url": req["url"]}, remaining)
        except CdpTimeout:
            url, _ = truncate_chars(req["url"], MAX_URL_CHARS)
            return ok({
                "tabId": tab["tabId"],
                "url": url,
                "title": "",
                "loading": True,
            })
        if isinstance(nav, dict) and nav.get("errorText"):
            return error("no_page")
        info = None
        while time.monotonic() < deadline:
            remaining = min(
                max(0.05, deadline - time.monotonic()),
                5.0,
            )
            expression = (
                "(() => ({url: location.href, title: document.title, "
                "loading: document.readyState !== 'complete'}))()"
            )
            try:
                value = eval_js(conn, expression, remaining)
            except CdpClosed:
                return error("tab_gone")
            except CdpError:
                time.sleep(0.05)
                continue
            if isinstance(value, dict):
                info = {
                    "url": str(value.get("url", "")),
                    "title": str(value.get("title", "")),
                    "loading": bool(value.get("loading")),
                }
                if not info["loading"]:
                    break
            time.sleep(0.05)
        if info is None:
            info = {"url": req["url"], "title": "", "loading": True}
        url, _ = truncate_chars(info["url"], MAX_URL_CHARS)
        title, _ = truncate_chars(info["title"], MAX_TITLE_CHARS)
        return ok({
            "tabId": tab["tabId"],
            "url": url,
            "title": title,
            "loading": info["loading"],
        })
    except CdpTimeout:
        return error("no_answer")
    except (CdpClosed, CdpError):
        return error("no_page")
    finally:
        if conn is not None:
            conn.close()
