import fcntl
import json
import os
import subprocess
import time
import urllib.request
from urllib.parse import urlparse

PROFILE = "/home/cua/.pasokon/browser"
CHROMIUM = "/usr/bin/chromium"
LOCK_FILE = PROFILE + "/.pasokon-lock"
PORT_FILE = PROFILE + "/DevToolsActivePort"
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))

def _http_json(port, path, timeout=0.6):
    try:
        url = "http://127.0.0.1:%d%s" % (port, path)
        with OPENER.open(url, timeout=timeout) as resp:
            raw = resp.read(1024 * 1024)
            if resp.status != 200:
                return None
            return clean_data(json.loads(raw.decode("utf-8")))
    except Exception:
        return None


def _port_file():
    try:
        with open(PORT_FILE, "r", encoding="utf-8") as handle:
            port = int(handle.readline().strip())
            path = handle.readline().strip()
        if port <= 0 or port >= 65536:
            return None
        return port, path
    except Exception:
        return None

def _version(port):
    data = _http_json(port, "/json/version")
    return data if isinstance(data, dict) else None


def _ws_path(version):
    if not isinstance(version, dict):
        return None
    ws = version.get("webSocketDebuggerUrl")
    if not isinstance(ws, str) or not ws.startswith("ws://"):
        return None
    return urlparse(ws).path


def find_port(wait=0.0):
    deadline = time.monotonic() + wait
    while True:
        found = _port_file()
        if found:
            port, path = found
            version = _version(port)
            if _ws_path(version) == path:
                return port
        if not _our_chromium_alive():
            return None
        if time.monotonic() >= deadline:
            raise CdpTimeout()
        time.sleep(0.05)


def _lock_pid():
    try:
        target = os.readlink(PROFILE + "/SingletonLock")
    except Exception:
        return None
    tail = target.rsplit("-", 1)[-1]
    return int(tail) if tail.isdigit() else None


def _is_our_chromium(pid):
    try:
        with open("/proc/%d/cmdline" % pid, "rb") as handle:
            raw = handle.read()
    except OSError:
        return False
    args = raw.split(b"\0")
    expected = ("--user-data-dir=" + PROFILE).encode("utf-8")
    return expected in args


def _our_chromium_alive():
    pid = _lock_pid()
    if pid is None:
        return False
    return _is_our_chromium(pid)


def _cleanup():
    lock_path = PROFILE + "/SingletonLock"
    if os.path.lexists(lock_path):
        pid = _lock_pid()
        if pid is not None and _is_our_chromium(pid):
            return False
        for name in ("SingletonLock", "SingletonSocket", "SingletonCookie"):
            try:
                os.unlink(PROFILE + "/" + name)
            except Exception:
                pass
    try:
        os.unlink(PORT_FILE)
    except Exception:
        pass
    return True


def ensure_browser():
    try:
        port = find_port()
    except CdpTimeout:
        port = None
    if port is not None:
        return port
    os.makedirs("/home/cua/.pasokon", mode=0o700, exist_ok=True)
    os.makedirs(PROFILE, mode=0o700, exist_ok=True)
    try:
        os.chmod(PROFILE, 0o700)
    except Exception:
        pass
    try:
        lock = open(LOCK_FILE, "a+")
    except Exception:
        return None
    try:
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
        try:
            port = find_port()
        except CdpTimeout:
            port = None
        if port is not None:
            return port
        if not _cleanup():
            return None
        args = [
            CHROMIUM,
            "--user-data-dir=" + PROFILE,
            "--remote-debugging-address=127.0.0.1",
            "--remote-debugging-port=0", "--no-first-run",
            "--no-default-browser-check",
            "about:blank",
        ]
        devnull = open(os.devnull, "wb")
        try:
            subprocess.Popen(
                args,
                stdin=devnull,
                stdout=devnull,
                stderr=devnull,
                start_new_session=True,
                close_fds=True,
            )
        finally:
            devnull.close()
        deadline = time.monotonic() + 10.0
        while time.monotonic() < deadline:
            try:
                port = find_port()
            except CdpTimeout:
                port = None
            if port is not None:
                return port
            time.sleep(0.05)
        return None
    finally:
        try:
            fcntl.flock(lock.fileno(), fcntl.LOCK_UN)
        except Exception:
            pass
        lock.close()


def _valid_id(tab_id):
    if not isinstance(tab_id, str) or len(tab_id) != 32:
        return False
    return all(char in "0123456789ABCDEF" for char in tab_id)


def _text(value):
    return value if isinstance(value, str) else ""


def list_tabs(port):
    data = _http_json(port, "/json/list", 1.0)
    if not isinstance(data, list):
        return None
    tabs = []
    for item in data:
        if not isinstance(item, dict) or item.get("type") != "page":
            continue
        tab_id = item.get("id")
        if not _valid_id(tab_id):
            continue
        ws = item.get("webSocketDebuggerUrl")
        if not isinstance(ws, str) or not ws.startswith("ws://"):
            ws = "ws://127.0.0.1:%d/devtools/page/%s" % (port, tab_id)
        tabs.append({
            "tabId": tab_id,
            "title": _text(item.get("title")),
            "url": _text(item.get("url")),
            "ws": ws,
        })
    return tabs


def browser_ws_url(port):
    found = _port_file()
    version = _version(port)
    if isinstance(version, dict):
        ws = version.get("webSocketDebuggerUrl")
        if isinstance(ws, str) and ws.startswith("ws://"):
            if found is None or _ws_path(version) == found[1]:
                return ws
    if found and found[0] == port and found[1].startswith("/"):
        return "ws://127.0.0.1:%d%s" % (port, found[1])
    return None


def new_tab(port):
    ws = browser_ws_url(port)
    if not ws:
        return None
    conn = Cdp(ws)
    try:
        result = conn.call(
            "Target.createTarget",
            {
                "url": "about:blank",
                "newWindow": False,
                "background": False,
            },
            5.0,
        )
        tab_id = result.get("targetId") if isinstance(result, dict) else None
    finally:
        conn.close()
    if not _valid_id(tab_id):
        return None
    return {
        "tabId": tab_id,
        "title": "",
        "url": "about:blank",
        "ws": "ws://127.0.0.1:%d/devtools/page/%s" % (port, tab_id),
    }
