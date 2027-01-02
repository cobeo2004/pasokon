# Login pages that act while they are filled, or are built in an odd way. Every value is made up.
import http.server
import json
import socketserver
import sys

SENT = []
USER = '<input id="user" name="user" autocomplete="username">'
PASS = '<input id="pass" name="pass" type="password">'
GO = '<button type="submit">Go</button>'


def form(inner, attrs='method="post" action="/sent"'):
    return "<form " + attrs + ">" + inner + "</form>"


def script(text):
    return "<script>const pass = document.getElementById('pass');" + text + "</script>"


def boxes(count, attrs=""):
    return "".join(
        '<input id="b' + str(i) + '" name="b' + str(i) + '" maxlength="1" '
        + (attrs if i == 0 else "") + ">"
        for i in range(count)
    )


SHADOW = """<my-login></my-login><script>
customElements.define('my-login', class extends HTMLElement {
  connectedCallback() {
    const root = this.attachShadow({mode: 'open'});
    root.innerHTML = `USER PASS`;
    root.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { fetch('/sent?enter', {method: 'POST'}); }
    });
  }
});
</script>""".replace("USER", USER).replace("PASS", PASS)

PAGES = {
    # The password field shows what it holds once something happens.
    "show_on_user": form(USER + PASS + GO) + script(
        "document.getElementById('user').addEventListener('input', () => { pass.type = 'text'; });"),
    "show_on_focus": form(USER + PASS + GO) + script(
        "pass.addEventListener('focus', () => { pass.type = 'text'; });"),
    "show_on_input": form(USER + PASS + GO) + script(
        "pass.addEventListener('input', () => { pass.type = 'text'; });"),
    "gone_on_user": form(USER + PASS + GO) + script(
        "document.getElementById('user').addEventListener('input', () => { pass.remove(); });"),
    # Served with a sandbox: the address of the site, and no origin.
    "sandbox": form(USER + PASS + GO),
    # The button does the login itself; the form alone would put the password in the address.
    "own_button": form(
        USER + PASS + '<button onclick="event.preventDefault(); '
        + "fetch('/sent?own', {method: 'POST'})" + '">Go</button>', ""),
    "unchecked": form(USER + PASS + '<input type="checkbox" required>' + GO),
    "first_box": form(boxes(6, 'autocomplete="one-time-code"') + GO),
    "sends_itself": form(boxes(6)) + script(
        "document.getElementById('b5').addEventListener('input', () => { document.forms[0].submit(); });"),
    "shadow_no_form": SHADOW,
    "fieldset": form("<fieldset disabled>" + USER + PASS + GO + "</fieldset>"),
    "named_like_ours": form(
        USER + PASS + '<input type="hidden" name="elements">'
        + '<input type="hidden" name="requestSubmit">' + GO),
    "closes": USER + PASS + script(
        "pass.addEventListener('keydown', (e) => { if (e.key === 'Enter') { window.close(); } });"),
}


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, body, kind="text/html; charset=utf-8", more=()):
        data = body.encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        for name, value in more:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        name = self.path.partition("?")[0].strip("/")
        if name == "sent":
            self.send(json.dumps(SENT), "application/json")
            SENT.clear()
            return
        more = [("Content-Security-Policy", "sandbox allow-scripts allow-forms")]
        self.send(
            "<title>" + name + "</title>" + PAGES.get(name, "ok"),
            more=more if name == "sandbox" else (),
        )

    def do_POST(self):
        length = int(self.headers.get("Content-Length") or 0)
        SENT.append([self.path, self.rfile.read(length).decode("utf-8")])
        self.send("<title>sent</title>")


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


Server(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
