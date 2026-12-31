import html
import http.server
import socketserver
import sys
import time
import urllib.parse

PORT = int(sys.argv[1])


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def send(self, body, code=200):
        data = body.encode()
        self.send_response(code)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def redirect(self, location):
        self.send_response(302)
        self.send_header("Location", location)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_GET(self):
        parsed = urllib.parse.urlsplit(self.path)
        path = parsed.path
        if path == "/health":
            self.send("ok")
        elif path == "/json/version":
            self.send(
                '{"webSocketDebuggerUrl": '
                '"ws://127.0.0.1:%d/devtools/browser/other"}' % PORT
            )
        elif path == "/hang":
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", "100000")
            self.end_headers()
            self.wfile.write(b"<html><body><h1>never finishes</h1>")
            self.wfile.flush()
            time.sleep(120)
        elif path == "/page2.html":
            self.send(
                "<html><head><title>Page Two</title></head><body>"
                "<h1>Page two</h1><button id='safe'>Safe</button>"
                "<script>document.getElementById('safe').onclick=function(){"
                "this.textContent='safe clicked';};</script>"
                "</body></html>"
            )
        elif path == "/form.html":
            self.send(
                "<html><head><title>Form</title></head><body><h1>Form</h1>"
                "<form id='form' action='/submitted' method='get'>"
                "<label for='name'>Name</label><input id='name' name='name'>"
                "<label for='note'>Note</label>"
                "<input id='note' name='note' value='old'>"
                "<button id='submit' type='submit'>Submit</button>"
                "</form></body></html>"
            )
        elif path == "/submitted":
            query = urllib.parse.parse_qs(parsed.query)
            name = query.get("name", [""])[0]
            note = query.get("note", [""])[0]
            self.send(
                "<html><head><title>Submitted</title></head><body>"
                "<h1>Submitted</h1><p id='result'>" + html.escape(name) + "</p>"
                "<p id='note'>" + html.escape(note) + "</p></body></html>"
            )
        elif path == "/covered.html":
            self.send(
                "<html><head><title>Covered</title></head><body>"
                "<button id='covered'>Covered</button>"
                "<div style='position:fixed;inset:0;background:rgba(0,0,0,0.01);"
                "z-index:10'></div></body></html>"
            )
        elif path == "/long.html":
            self.send(
                "<html><head><title>Long</title></head><body>"
                "<div style='height:3000px'>spacer</div>"
                "<button id='far'>Far button</button>"
                "<script>document.getElementById('far').onclick=function(){"
                "document.title='Far clicked';};</script>"
                "</body></html>"
            )
        elif path == "/sizes.html":
            title = "T" * 600
            label = "N" * 250
            value = "V" * 1500
            self.send(
                "<html><head><title>" + title + "</title></head><body>"
                "<input id='big' aria-label='" + label + "' value='small'>"
                "<textarea id='area' aria-label='Area'>" + value + "</textarea>"
                "</body></html>"
            )
        elif path == "/longurl":
            self.redirect("/sizes.html?x=" + "x" * 9000)
        elif path == "/password.html":
            self.send(
                "<html><head><title>Password</title></head><body><form>"
                "<label for='plain'>Plain</label>"
                "<input id='plain' name='plain' value='shown'>"
                "<label for='pw'>Password</label>"
                "<input id='pw' name='pw' type='password' value='s3cr3t-pw'>"
                "<label for='pwt'>Shown</label>"
                "<input id='pwt' autocomplete='new-password' value='shown-secret'>"
                "<label for='pwc'>Current</label>"
                "<input id='pwc' autocomplete='section-a current-password' "
                "value='current-secret'>"
                "<textarea id='ta-secret' autocomplete='new-password'>"
                "SECRET-TA</textarea>"
                "<div id='ce-secret' contenteditable role='textbox' "
                "autocomplete='new-password'>SECRET-CE</div>"
                "<div id='ce-nest' contenteditable "
                "autocomplete='current-password'><a href='#'>"
                "SECRET-NEST</a></div>"
                "<label id='wrap-label'>Pass "
                "<textarea autocomplete='current-password'>SECRET-LAB</textarea>"
                "</label>"
                "<input id='by-label' aria-labelledby='wrap-label' value='x'>"
                "<div id='by-target'>Named "
                "<textarea autocomplete='new-password'>SECRET-BY</textarea></div>"
                "<input id='by-aria' aria-labelledby='by-target' value='x'>"
                "<div id='wrap-named' role='button'>Wrap "
                "<textarea autocomplete='new-password'>SECRET-NAMED</textarea></div>"
                "<label for='inside-label'>Inner "
                "<textarea autocomplete='new-password'>SECRET-INNER</textarea>"
                "</label><input id='inside-label' value='x'>"
                "</form></body></html>"
            )
        elif path == "/text.html":
            self.send(
                "<html><head><title>Text</title></head><body>"
                "<input id='pw' type='password' value='secret'>"
                "<p>First paragraph</p><p>Second paragraph</p>"
                "<div style='display:none'>Hidden text</div>"
                "</body></html>"
            )
        elif path == "/empty.html":
            self.send(
                "<html><head><title>Empty</title></head><body>"
                "<style>.a{content:\"STYLE-SOURCE\"}</style>"
                "<div id='root'></div>"
                "<script>const API=\"SCRIPT-SOURCE\";</script>"
                "</body></html>"
            )
        elif path == "/move.html":
            self.send(
                "<html><head><title>Move</title></head><body>"
                "<input id='a' value='old'><input id='b' value=''>"
                "<script>document.getElementById('a').addEventListener("
                "'input', function () { if (!document.getElementById('a').value) "
                "document.getElementById('b').focus(); });</script>"
                "</body></html>"
            )
        elif path == "/smooth.html":
            self.send(
                "<html><head><title>Smooth</title><style>"
                "html { scroll-behavior: smooth; }"
                "</style></head><body>"
                "<div style='height:3000px'>spacer</div>"
                "<button id='smooth'>Smooth button</button>"
                "<script>document.getElementById('smooth').onclick=function(){"
                "document.title='Smooth clicked';};</script>"
                "</body></html>"
            )
        elif path == "/dblclick.html":
            self.send(
                "<html><head><title>Double</title></head><body>"
                "<button id='two'>Two</button>"
                "<button id='three'>Three</button>"
                "<script>window.counts={two:{click:0,dbl:0},three:{click:0,dbl:0}};"
                "['two','three'].forEach(function(id){"
                "var el=document.getElementById(id);"
                "el.addEventListener('click',function(){window.counts[id].click+=1;});"
                "el.addEventListener('dblclick',"
                "function(){window.counts[id].dbl+=1;});"
                "});</script></body></html>"
            )
        elif path == "/wrap.html":
            self.send(
                "<html><head><title>Wrap</title><style>"
                ".box { width: 11em; font-size: 18px; line-height: 100px; "
                "word-break: break-all; }"
                ".box a { line-height: 100px; }"
                "</style></head><body>"
                "<div class='box'><a id='wrap' href='#'>"
                "wrapped link text across two lines</a></div>"
                "<div id='wrapped'></div><script>"
                "document.getElementById('wrap').addEventListener('click', "
                "function(event){event.preventDefault();"
                "document.getElementById('wrapped').textContent='wrapped clicked';});"
                "</script></body></html>"
            )
        elif path == "/type.html":
            self.send(
                "<html><head><title>Type</title></head><body>"
                "<input id='disabled' value='stay' disabled>"
                "<input id='readonly' value='stay' readonly>"
                "<input id='check' type='checkbox'>"
                "<div id='plain'>plain text</div>"
                "<input id='editable' value=''>"
                "</body></html>"
            )
        elif path == "/surrogate.html":
            self.send(
                "<html><head><title>Start</title></head><body>"
                "<input id='broken' value=''><div id='text'></div><script>"
                "document.title='bad \\ud83d title';"
                "document.getElementById('text').innerText='bad \\ud83d text';"
                "document.getElementById('broken').value='bad \\ud83d value';"
                "</script></body></html>"
            )
        elif path == "/alert.html":
            self.send(
                "<html><head><title>Alert</title></head><body>"
                "<button id='alert'>Alert</button>"
                "<script>document.getElementById('alert').onclick=function(){"
                "alert('hi');};</script></body></html>"
            )
        elif path == "/cookie.html":
            self.send(
                "<html><head><title>Cookie</title></head><body>"
                "<h1>Cookie page</h1></body></html>"
            )
        else:
            self.send(
                "<html><head><title>Page One</title></head><body>"
                "<h1>Page one</h1><a id='link2' href='/page2.html'>Page Two</a>"
                "<input id='field' value=''>"
                "<button id='go'>Go</button><div id='out'></div>"
                "<script>document.getElementById('go').onclick=function(){"
                "document.getElementById('out').textContent='clicked';};"
                "</script></body></html>"
            )


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True


Server(("127.0.0.1", PORT), Handler).serve_forever()
