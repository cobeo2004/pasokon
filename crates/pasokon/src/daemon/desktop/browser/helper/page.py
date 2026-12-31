import json
import time
MAX_TEXT_BYTES = 32 * 1024
MAX_ELEMENTS = 200
MAX_VALUE_BYTES = 64 * 1024
def _ok(result):
    return {"ok": True, "result": result}
def _error(code):
    return {"ok": False, "error": code}
def _tab(port, tab_id, missing="tab_gone"):
    tabs = chrome.list_tabs(port)
    if tabs is None: return None, _error("backend")
    if tab_id is None: return (tabs[0], None) if tabs else (None, _error(missing))
    for tab in tabs:
        if tab["tabId"] == tab_id: return tab, None
    return None, _error(missing)
def _session(port, tab_id, work, missing="tab_gone", timeout=5.0):
    tab, problem = _tab(port, tab_id, missing)
    if problem is not None: return problem
    conn = None
    try:
        conn = Cdp(tab["ws"], timeout)
        return work(tab, conn)
    except CdpTimeout:
        return _error("no_answer")
    except CdpClosed:
        return _error("tab_gone")
    except CdpError:
        return _error("backend")
    finally:
        if conn is not None: conn.close()
def _eval(conn, expression, timeout=5.0):
    result = conn.call("Runtime.evaluate", {"expression": expression, "returnByValue": True}, timeout)
    if result.get("exceptionDetails"): raise CdpError()
    inner = result.get("result")
    return inner.get("value") if isinstance(inner, dict) else None
def _js_error(value):
    if not isinstance(value, dict): return _error("backend")
    code = value.get("error")
    if code is None: return None
    return _error(code if code in ("bad_selector", "no_element", "covered") else "backend")
STATE_JS = r"""(() => {
const vis = el => { if (!el || !el.getClientRects || !el.getClientRects().length) return false; const r = el.getBoundingClientRect(); if (!(r.width > 0 && r.height > 0)) return false; const s = getComputedStyle(el); return s.display !== 'none' && s.visibility !== 'hidden' && s.visibility !== 'collapse' && parseFloat(s.opacity || '1') !== 0; };
const safe = v => { try { return String(v); } catch (e) { return ''; } };
const roleOf = el => { if (el.tagName === 'INPUT' && el.type === 'password') return 'password'; const attr = el.getAttribute('role'); if (attr && attr.trim()) return attr.trim().split(/\s+/)[0]; if (el.tagName === 'A') return 'link'; if (el.tagName === 'BUTTON') return 'button'; if (el.tagName === 'TEXTAREA') return 'textbox'; if (el.tagName === 'SELECT') return el.multiple ? 'listbox' : 'combobox'; if (el.tagName === 'INPUT') { const t = (el.type || 'text').toLowerCase(); if (t === 'password') return 'password'; if (t === 'checkbox') return 'checkbox'; if (t === 'radio') return 'radio'; if (t === 'range') return 'slider'; if (['submit','button','reset','image'].includes(t)) return 'button'; return 'textbox'; } if (el.isContentEditable || el.hasAttribute('contenteditable')) return 'textbox'; return 'generic'; };
const nameOf = el => { const aria = el.getAttribute('aria-label'); if (aria && aria.trim()) return aria.trim(); const by = el.getAttribute('aria-labelledby'); if (by) { const txt = by.split(/\s+/).map(id => { const n = document.getElementById(id); return n ? (n.innerText || n.textContent || '') : ''; }).join(' ').trim(); if (txt) return txt.replace(/\s+/g, ' '); } if (el.labels && el.labels.length) { const txt = Array.from(el.labels).map(l => l.innerText || l.textContent || '').join(' ').trim(); if (txt) return txt.replace(/\s+/g, ' '); } if (el.tagName === 'INPUT' && ['button','submit','reset'].includes((el.type || '').toLowerCase())) { const v = safe(el.value).trim(); if (v) return v; } const text = safe(el.innerText || el.textContent || '').trim(); if (text) return text.replace(/\s+/g, ' '); const ph = el.getAttribute('placeholder'); return ph && ph.trim() ? ph.trim() : ''; };
const valueOf = el => { if (el.tagName === 'INPUT' && el.type === 'password') return null; if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT') return safe(el.value); if (el.isContentEditable || el.hasAttribute('contenteditable')) return safe(el.innerText || el.textContent || ''); return null; };
const idUnique = node => { try { return document.querySelectorAll('#' + CSS.escape(node.id)).length === 1; } catch (e) { return false; } };
const selectorOf = el => {
  const unique = s => { try { const l = document.querySelectorAll(s); return l.length === 1 && l[0] === el; } catch (e) { return false; } };
  if (el.id) { const s = '#' + CSS.escape(el.id); if (unique(s)) return s; }
  const parts = []; let cur = el;
  while (cur && cur.nodeType === 1 && cur !== document.documentElement) {
    if (cur !== el && cur.id && idUnique(cur)) { parts.unshift('#' + CSS.escape(cur.id)); return parts.join(' > '); }
    let part = cur.tagName.toLowerCase(); const parent = cur.parentElement;
    if (parent) { const same = Array.from(parent.children).filter(c => c.tagName === cur.tagName); if (same.length > 1) part += ':nth-of-type(' + (same.indexOf(cur) + 1) + ')'; }
    parts.unshift(part); cur = parent; }
  if (cur === document.documentElement) parts.unshift('html');
  return parts.join(' > '); };
let text = (document.body ? document.body.innerText : (document.documentElement ? document.documentElement.innerText : '')) || '';
let truncated = false; const chars = Array.from(text);
if (chars.length > 32768) { text = chars.slice(0, 32768).join(''); truncated = true; }
const elements = [];
for (const el of document.querySelectorAll('a, button, input, textarea, select, [role], [contenteditable]')) {
  if (!vis(el)) continue; if (elements.length >= 200) { truncated = true; break; }
  const r = el.getBoundingClientRect();
  elements.push({selector: selectorOf(el), role: roleOf(el), name: nameOf(el), value: valueOf(el), x: r.left, y: r.top, width: r.width, height: r.height}); }
return {url: location.href, title: document.title, loading: document.readyState !== 'complete', text, elements, truncated};
})()"""
def open_page(req):
    port = chrome.ensure_browser()
    if port is None: return _error("backend")
    deadline = time.monotonic() + 10.0
    tabs = chrome.list_tabs(port)
    if req.get("newTab") or not tabs:
        tab = chrome.new_tab(port)
        if tab is None: return _error("no_page")
    else:
        tab = tabs[0]
    conn = None
    try:
        conn = Cdp(tab["ws"], 5.0)
        try:
            conn.call("Page.bringToFront", {}, max(0.05, deadline - time.monotonic()))
            nav = conn.call("Page.navigate", {"url": req["url"]}, max(0.05, deadline - time.monotonic()))
        except CdpTimeout:
            return _ok({"tabId": tab["tabId"], "url": req["url"], "title": "", "loading": True})
        if isinstance(nav, dict) and nav.get("errorText"): return _error("no_page")
        info = None
        while time.monotonic() < deadline:
            try:
                value = _eval(conn, "(() => ({url: location.href, title: document.title, loading: document.readyState !== 'complete'}))()", min(max(0.05, deadline - time.monotonic()), 5.0))
            except CdpError:
                time.sleep(0.05); continue
            if isinstance(value, dict):
                info = {"url": str(value.get("url", "")), "title": str(value.get("title", "")), "loading": bool(value.get("loading"))}
                if not info["loading"]: break
            time.sleep(0.05)
        if info is None: info = {"url": req["url"], "title": "", "loading": True}
        return _ok({"tabId": tab["tabId"], "url": info["url"], "title": info["title"], "loading": info["loading"]})
    except CdpTimeout:
        return _error("no_answer")
    except (CdpClosed, CdpError):
        return _error("no_page")
    finally:
        if conn is not None: conn.close()
def state_page(req):
    port = chrome.find_port()
    if port is None: return _ok({"tabs": [], "page": None})
    tabs = chrome.list_tabs(port)
    if tabs is None: return _ok({"tabs": [], "page": None})
    public = [{"tabId": t["tabId"], "title": t["title"], "url": t["url"]} for t in tabs]
    tab_id = req.get("tabId")
    if tab_id is not None:
        tab = next((item for item in tabs if item["tabId"] == tab_id), None)
        if tab is None: return _error("tab_gone")
    else:
        tab = tabs[0] if tabs else None
    if tab is None: return _ok({"tabs": public, "page": None})
    def work(_tab, conn):
        value = _eval(conn, STATE_JS, 5.0)
        if not isinstance(value, dict): return _error("backend")
        text = value.get("text") if isinstance(value.get("text"), str) else ""
        raw = text.encode("utf-8"); cut = len(raw) > MAX_TEXT_BYTES
        text = raw[:MAX_TEXT_BYTES].decode("utf-8", "ignore") if cut else text
        elements = value.get("elements") if isinstance(value.get("elements"), list) else []
        page = {"tabId": tab["tabId"], "url": str(value.get("url", "")), "title": str(value.get("title", "")), "loading": bool(value.get("loading")), "text": text, "elements": elements[:MAX_ELEMENTS], "truncated": bool(value.get("truncated")) or cut or len(elements) > MAX_ELEMENTS}
        return _ok({"tabs": public, "page": page})
    return _session(port, tab_id, work)
def _click_js(selector):
    return (r"(() => { let el; try { el = document.querySelector(" + json.dumps(selector, ensure_ascii=True) + r") } catch (e) { return {error:'bad_selector'}; } if (!el) return {error:'no_element'}; try { el.scrollIntoView({block:'center', inline:'center'}); } catch (e) {} const r = el.getBoundingClientRect(); if (!(r.width > 0 && r.height > 0)) return {error:'covered'}; const x = r.left + r.width / 2, y = r.top + r.height / 2; const hit = document.elementFromPoint(x, y); if (!hit || !(hit === el || el.contains(hit))) return {error:'covered'}; return {ok:true, x:x, y:y}; })()")
def click_page(req):
    port = chrome.ensure_browser()
    if port is None: return _error("backend")
    def work(_tab, conn):
        conn.call("Page.bringToFront", {}, 5.0)
        selector = req.get("selector")
        if selector is not None:
            value = _eval(conn, _click_js(selector), 5.0)
            problem = _js_error(value)
            if problem is not None: return problem
            x, y = value.get("x"), value.get("y")
            if not isinstance(x, (int, float)) or not isinstance(y, (int, float)): return _error("backend")
        else:
            x, y = req.get("x"), req.get("y")
            if not isinstance(x, (int, float)) or not isinstance(y, (int, float)): return _error("bad_request")
        button = req.get("button", "left"); masks = {"left": 1, "right": 2, "middle": 4}
        if button not in masks: return _error("bad_request")
        common = {"x": x, "y": y, "button": button, "clickCount": req.get("count", 1)}
        conn.call_pair("Input.dispatchMouseEvent", dict(common, type="mousePressed", buttons=masks[button]), "Input.dispatchMouseEvent", dict(common, type="mouseReleased", buttons=0), 5.0)
        return _ok({"x": float(x), "y": float(y)})
    return _session(port, req.get("tabId"), work)
def _type_js(selector, clear):
    target = ("let el = document.activeElement;" if selector is None else "let el; try { el = document.querySelector(" + json.dumps(selector, ensure_ascii=True) + ") } catch (e) { return {error:'bad_selector'}; } if (!el) return {error:'no_element'};")
    clearing = (" if (el && el !== document.body) { try { if (el.isContentEditable) { el.textContent = ''; el.dispatchEvent(new Event('input', {bubbles:true})); } else if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA') { const proto = el.tagName === 'INPUT' ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype; const setter = Object.getOwnPropertyDescriptor(proto, 'value'); if (setter && setter.set) setter.set.call(el, ''); else el.value = ''; el.dispatchEvent(new Event('input', {bubbles:true})); el.dispatchEvent(new Event('change', {bubbles:true})); } } catch (e) {} }" if clear else "")
    return r"(() => { " + target + r" if (el && typeof el.focus === 'function') { try { el.focus(); } catch (e) {} }" + clearing + r" return {ok:true}; })()"
def type_page(req):
    port = chrome.ensure_browser()
    if port is None: return _error("backend")
    def work(_tab, conn):
        selector, clear = req.get("selector"), bool(req.get("clear"))
        if selector is not None or clear:
            problem = _js_error(_eval(conn, _type_js(selector, clear), 5.0))
            if problem is not None: return problem
        conn.call("Input.insertText", {"text": req.get("text", "")}, 5.0)
        if req.get("submit"):
            down = {"type": "keyDown", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13, "text": "\r"}
            up = {"type": "keyUp", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13}
            conn.call_pair("Input.dispatchKeyEvent", down, "Input.dispatchKeyEvent", up, 5.0)
        return _ok({})
    return _session(port, req.get("tabId"), work)
def _exception_text(details):
    exc = details.get("exception")
    if isinstance(exc, dict):
        desc = exc.get("description")
        if isinstance(desc, str) and desc: return desc[:500]
        value = exc.get("value")
        if isinstance(value, str): return value[:500]
        if value is not None:
            try:
                return json.dumps(value, ensure_ascii=False)[:500]
            except Exception:
                pass
    text = details.get("text")
    return (text if isinstance(text, str) and text else "Script error")[:500]
def eval_page(req):
    port = chrome.ensure_browser()
    if port is None: return _error("backend")
    def work(_tab, conn):
        result = conn.call("Runtime.evaluate", {"expression": req.get("script", ""), "awaitPromise": True, "returnByValue": True}, 10.0)
        if result.get("exceptionDetails"): return _ok({"error": _exception_text(result["exceptionDetails"])})
        inner = result.get("result") if isinstance(result.get("result"), dict) else {}
        value = inner["value"] if "value" in inner else None
        if len(json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")) > MAX_VALUE_BYTES: return _error("value_too_large")
        return _ok({"value": value})
    return _session(port, req.get("tabId"), work)
