import html
import http.server
import json
import socketserver
import sys
import urllib.parse

PORT = int(sys.argv[1])
OTHER = 18767 if PORT == 18766 else 18766

RECORDS = []
EVENTS = []
FLOWS = {}


def page(title, body):
    return (
        "<html><head><title>" + title + "</title></head><body>"
        + body + "</body></html>"
    )


def tracked_form(case):
    return page(
        "Tracked",
        """
<form method="post" action="/submitted?case=tracker">
<input id="user" name="user">
<input id="pass" name="pass" type="password">
<button id="submit" type="submit">Go</button>
</form>
<div id="state"></div>
<script>
window.state = {};
for (const input of document.querySelectorAll('input')) {
  const desc = Object.getOwnPropertyDescriptor(
    HTMLInputElement.prototype, 'value');
  let tracked = input.value;
  Object.defineProperty(input, 'value', {
    configurable: true,
    get() { return desc.get.call(this); },
    set(v) { tracked = String(v); desc.set.call(this, v); },
  });
  input.addEventListener('input', function () {
    window.state[input.name] = desc.get.call(input);
    window.tracked = tracked;
    document.getElementById('state').textContent =
      JSON.stringify(window.state);
  });
}
</script>
""",
    )


PAGES = {
    "/plain.html": page(
        "Plain",
        """
<h1>Login</h1>
<form method="post" action="/submitted?case=plain">
<label for="user">User</label>
<input id="user" name="user" autocomplete="username">
<label for="pass">Password</label>
<input id="pass" name="pass" type="password" autocomplete="current-password">
<button id="submit" type="submit">Sign in</button>
</form>
""",
    ),
    "/umlaut.html": page(
        "Umlaut",
        """
<form method="post" action="/submitted?case=umlaut">
<input id="user" name="user" autocomplete="username">
<input id="pass" name="pass" type="password">
<button type="submit">Go</button>
</form>
""",
    ),
    "/tracker.html": tracked_form("tracker"),
    "/user_first.html": page(
        "User First",
        """
<form method="post" action="/user_step">
<input type="hidden" name="flow" value="flow">
<input id="username" name="username" autocomplete="username">
<button type="submit">Next</button>
</form>
""",
    ),
    "/six.html": page(
        "Six Boxes",
        """
<form method="post" action="/submitted?case=six">
<input id="b1" name="b1" maxlength="1">
<input id="b2" name="b2" maxlength="1">
<input id="b3" name="b3" maxlength="1">
<input id="b4" name="b4" maxlength="1">
<input id="b5" name="b5" maxlength="1">
<input id="b6" name="b6" maxlength="1">
<button type="submit">Go</button>
</form>
""",
    ),
    "/six_auto.html": page(
        "Six Auto Boxes",
        """
<form method="post" action="/submitted?case=six_auto">
<input id="b1" name="b1" maxlength="1" autocomplete="one-time-code">
<input id="b2" name="b2" maxlength="1" autocomplete="one-time-code">
<input id="b3" name="b3" maxlength="1" autocomplete="one-time-code">
<input id="b4" name="b4" maxlength="1" autocomplete="one-time-code">
<input id="b5" name="b5" maxlength="1" autocomplete="one-time-code">
<input id="b6" name="b6" maxlength="1" autocomplete="one-time-code">
<button type="submit">Go</button>
</form>
""",
    ),
    "/beside.html": page(
        "Beside",
        """
<form method="post" action="/submitted?case=beside">
<input id="login-user" name="login_user" autocomplete="username">
<input id="login-pass" name="login_pass" type="password"
 autocomplete="current-password">
<button type="submit">Sign in</button>
</form>
<form method="post" action="/submitted?case=signup">
<input id="signup-email" name="signup_email" type="email"
 autocomplete="email">
<input id="signup-pass" name="signup_pass" type="password"
 autocomplete="new-password">
<button type="submit">Sign up</button>
</form>
""",
    ),
    "/two_passwords.html": page(
        "Two Passwords",
        """
<form method="post" action="/submitted?case=two">
<input id="user" name="user" autocomplete="username">
<input id="pass1" name="pass1" type="password">
<input id="pass2" name="pass2" type="password">
<button type="submit">Go</button>
</form>
""",
    ),
    "/current_password.html": page(
        "Current Password",
        """
<form method="post" action="/submitted?case=current">
<input id="user" name="user" autocomplete="username">
<input id="pass1" name="pass1" type="password">
<input id="pass2" name="pass2" type="password"
 autocomplete="current-password">
<button type="submit">Go</button>
</form>
""",
    ),
    "/noform.html": page(
        "No Form",
        """
<input id="user" autocomplete="username">
<input id="pass" type="password">
<div id="out"></div>
<script>
window.entered = false;
for (const el of [document.getElementById('user'), document.getElementById('pass')]) {
  el.addEventListener('keydown', function (e) {
    if (e.key === 'Enter') {
      window.entered = true;
      fetch('/event', {
        method: 'POST',
        headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({
          case: 'noform',
          user: document.getElementById('user').value,
          pass: document.getElementById('pass').value,
        }),
      });
    }
  });
}
</script>
""",
    ),
    "/enable_button.html": page(
        "Enable",
        """
<form method="post" action="/submitted?case=enable">
<input id="user" name="user" autocomplete="username">
<input id="pass" name="pass" type="password">
<button id="submit" type="submit" disabled>Go</button>
</form>
<script>
let timer = null;
for (const el of document.querySelectorAll('input')) {
  el.addEventListener('input', function () {
    clearTimeout(timer);
    timer = setTimeout(function () {
      document.getElementById('submit').disabled = false;
    }, 120);
  });
}
</script>
""",
    ),
    "/stay_disabled.html": page(
        "Stay Disabled",
        """
<form method="post" action="/submitted?case=stay">
<input id="user" name="user" autocomplete="username">
<input id="pass" name="pass" type="password">
<button id="submit" type="submit" disabled>Go</button>
</form>
""",
    ),
    "/ignored.html": page(
        "Ignored",
        """
<form method="post" action="/submitted?case=ignored">
<input id="hidden-user" name="hidden_user" autocomplete="username"
 style="display:none">
<input id="readonly-user" name="readonly_user" readonly>
<input id="real-user" name="real_user" autocomplete="username">
<input id="hidden-pass" name="hidden_pass" type="password"
 style="visibility:hidden">
<input id="readonly-pass" name="readonly_pass" type="password" readonly>
<input id="real-pass" name="real_pass" type="password">
<input id="hidden-code" name="code" autocomplete="one-time-code"
 style="display:none">
<input id="disabled-code" name="code" autocomplete="one-time-code" disabled>
<button type="submit">Go</button>
</form>
""",
    ),
    "/shadow.html": page(
        "Shadow",
        """
<my-login></my-login>
<script>
customElements.define('my-login', class extends HTMLElement {
  connectedCallback() {
    const root = this.attachShadow({mode: 'open'});
    root.innerHTML = `
      <form method="post" action="/submitted?case=shadow">
        <input id="shadow-user" name="shadow_user" autocomplete="username">
        <input id="shadow-pass" name="shadow_pass" type="password">
        <input id="shadow-code" name="shadow_code"
          autocomplete="one-time-code">
        <button type="submit">Go</button>
      </form>`;
  }
});
</script>
""",
    ),
    "/frame_same.html": page(
        "Frame Same",
        """
<h1>Frame page</h1>
<iframe id="frame" src="/plain.html"></iframe>
""",
    ),
    "/frame_other.html": page(
        "Frame Other",
        """
<h1>Frame page</h1>
<iframe id="frame" src="http://127.0.0.1:"""
        + str(OTHER)
        + """/plain.html"></iframe>
""",
    ),
    "/wrong_origin.html": page(
        "Wrong Origin",
        """
<form method="post" action="/submitted?case=wrong">
<input id="user" name="user" autocomplete="username">
<input id="pass" name="pass" type="password">
<button type="submit">Go</button>
</form>
<script>
window.__inputs = [];
for (const el of document.querySelectorAll('input')) {
  el.addEventListener('input', function () {
    window.__inputs.push(el.id);
  });
}
</script>
""",
    ),
    "/hostile.html": page(
        "Hostile",
        """
<form method="post" action="/submitted?case=hostile">
<input id="user" name="user" autocomplete="username">
<input id="pass" name="pass" type="password">
<input id="otp" name="otp" autocomplete="one-time-code">
<button type="submit">Go</button>
</form>
<script>
try {
  Object.defineProperty(HTMLInputElement.prototype, 'value', {
    configurable: true,
    get() { return 'hacked'; },
    set(v) {},
  });
} catch (e) {}
try {
  Object.defineProperty(Document.prototype, 'location', {
    configurable: true,
    get() { return {origin: 'https://evil.test', href: 'https://evil.test/'}; },
  });
} catch (e) {}
try {
  Object.defineProperty(window, 'location', {
    configurable: true,
    value: {origin: 'https://evil.test', href: 'https://evil.test/'},
  });
} catch (e) {}
try {
  location.assign = function () {};
  location.replace = function () {};
} catch (e) {}
document.querySelectorAll = function () { return []; };
document.getElementById = function () { return null; };
Array.prototype.filter = function () { return []; };
Array.prototype.map = function () { return []; };
Array.prototype.includes = function () { return false; };
Array.prototype.some = function () { return false; };
Array.prototype.push = function () { return 0; };
Array.prototype.join = function () { return ''; };
</script>
""",
    ),
    "/state.html": page(
        "State",
        """
<form method="post" action="/submitted?case=state">
<input id="user" name="user" autocomplete="username">
<input id="pass" name="pass" type="password">
<input id="otp" name="otp" autocomplete="one-time-code">
<button type="submit">Go</button>
</form>
""",
    ),
}


def password_page():
    return page(
        "Password Step",
        """
<form method="post" action="/password_step">
<input type="hidden" name="flow" value="flow">
<input id="password" name="password" type="password">
<button type="submit">Next</button>
</form>
""",
    )


def code_page():
    return page(
        "Code Step",
        """
<form method="post" action="/code_step">
<input type="hidden" name="flow" value="flow">
<input id="code" name="code" autocomplete="one-time-code">
<button type="submit">Finish</button>
</form>
""",
    )


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def send(self, body, code=200, kind="text/html; charset=utf-8"):
        data = body.encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        parsed = urllib.parse.urlsplit(self.path)
        path = parsed.path
        if path == "/health":
            self.send("ok", kind="text/plain")
        elif path == "/recorded":
            body = json.dumps({"records": RECORDS, "events": EVENTS})
            self.send(body, kind="application/json")
        elif path in PAGES:
            self.send(PAGES[path])
        else:
            self.send(page("Missing", "<h1>Missing</h1>"), code=404)

    def do_POST(self):
        parsed = urllib.parse.urlsplit(self.path)
        path = parsed.path
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length) if length else b""
        if path == "/reset":
            RECORDS.clear()
            EVENTS.clear()
            FLOWS.clear()
            self.send("{}", kind="application/json")
            return
        if path == "/event":
            try:
                EVENTS.append(json.loads(raw.decode("utf-8")))
            except Exception:
                pass
            self.send("{}", kind="application/json")
            return
        form = {
            k: v[0]
            for k, v in urllib.parse.parse_qs(
                raw.decode("utf-8"), keep_blank_values=True).items()
        }
        if path == "/submitted":
            query = urllib.parse.parse_qs(parsed.query)
            case = query.get("case", [""])[0]
            RECORDS.append({"case": case, "fields": form})
            self.send(page("Submitted", "<h1>Submitted</h1>"))
            return
        if path == "/user_step":
            FLOWS["flow"] = {"username": form.get("username", "")}
            self.send(password_page())
            return
        if path == "/password_step":
            flow = FLOWS.setdefault("flow", {})
            flow["password"] = form.get("password", "")
            self.send(code_page())
            return
        if path == "/code_step":
            flow = FLOWS.setdefault("flow", {})
            flow["code"] = form.get("code", "")
            RECORDS.append({"case": "flow", "fields": dict(flow)})
            self.send(page("Done", "<h1>Done</h1>"))
            return
        self.send(page("Missing", "<h1>Missing</h1>"), code=404)


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


Server(("127.0.0.1", PORT), Handler).serve_forever()
