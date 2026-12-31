MAX_TEXT_BYTES = 32 * 1024
MAX_ELEMENTS = 200


def _state_result(tabs, tab, value, truncated):
    text = value.get("text")
    if not isinstance(text, str):
        text = ""
    raw = text.encode("utf-8")
    cut = len(raw) > MAX_TEXT_BYTES
    if cut:
        text = raw[:MAX_TEXT_BYTES].decode("utf-8", "ignore")
    truncated = truncated or bool(value.get("truncated")) or cut
    page_title, title_cut = truncate_chars(
        str(value.get("title", "")),
        MAX_TITLE_CHARS,
    )
    page_url, url_cut = truncate_chars(
        str(value.get("url", "")),
        MAX_URL_CHARS,
    )
    truncated = truncated or title_cut or url_cut
    elements_raw = value.get("elements")
    if not isinstance(elements_raw, list):
        elements_raw = []
    if len(elements_raw) > MAX_ELEMENTS:
        truncated = True
    elements = []
    for item in elements_raw[:MAX_ELEMENTS]:
        if not isinstance(item, dict):
            continue
        name = item.get("name")
        if not isinstance(name, str):
            name = ""
        name, name_cut = truncate_chars(name, MAX_NAME_CHARS)
        value_text = item.get("value")
        value_cut = False
        if isinstance(value_text, str):
            value_text, value_cut = truncate_chars(
                value_text,
                MAX_VALUE_CHARS,
            )
        else:
            value_text = None
        truncated = truncated or name_cut or value_cut
        elements.append({
            "selector": str(item.get("selector", "")),
            "role": str(item.get("role", "")),
            "name": name,
            "value": value_text,
            "x": item.get("x"),
            "y": item.get("y"),
            "width": item.get("width"),
            "height": item.get("height"),
        })
    page = {
        "tabId": tab["tabId"],
        "url": page_url,
        "title": page_title,
        "loading": bool(value.get("loading")),
        "text": text,
        "elements": elements,
        "truncated": truncated,
    }
    return ok({"tabs": tabs, "page": page})


def state_page(req):
    try:
        port = find_port(wait=5.0)
    except CdpTimeout:
        return error("no_answer")
    if port is None:
        return ok({"tabs": [], "page": None})
    tabs = list_tabs(port)
    if tabs is None:
        return error("no_answer")
    truncated = False
    public = []
    for tab in tabs:
        title, title_cut = truncate_chars(tab["title"], MAX_TITLE_CHARS)
        url, url_cut = truncate_chars(tab["url"], MAX_URL_CHARS)
        truncated = truncated or title_cut or url_cut
        public.append({
            "tabId": tab["tabId"],
            "title": title,
            "url": url,
        })
    tab_id = req.get("tabId")
    if tab_id is not None:
        tab = next(
            (item for item in tabs if item["tabId"] == tab_id),
            None,
        )
        if tab is None:
            return error("tab_gone")
    else:
        tab = tabs[0] if tabs else None
    if tab is None:
        return ok({"tabs": public, "page": None})

    def work(_tab, conn):
        value = eval_js(conn, STATE_JS, 5.0)
        if not isinstance(value, dict):
            return error("backend")
        return _state_result(public, tab, value, truncated)

    return run_tab(tab, work)
