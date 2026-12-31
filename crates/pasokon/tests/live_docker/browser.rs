use std::collections::BTreeSet;
use std::process::Command;
use std::time::{Duration, Instant};

use cua_spacesd_client::{Command as CuaCommand, SpacesdClient, UploadOptions};
use pasokon::backend::SpaceBackend;
use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::setup;
use crate::tools::{self, Deploy, start_daemon, tool, tool_ok, wait_space};

const PORT: u16 = 18765;
const SERVER_PATH: &str = "/home/cua/.pasokon/server.py";
const LOCK_HOLDER: &str = r#"import fcntl, os, time
profile = "/home/cua/.pasokon/browser"
os.makedirs(profile, mode=0o700, exist_ok=True)
handle = open(profile + "/.pasokon-lock", "a+")
fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
open("/tmp/pasokon-lock-held", "w").write("1")
time.sleep(2.0)
"#;
const SERVER_PY: &str = r#"import html, http.server, socketserver, sys, time, urllib.parse
PORT = int(sys.argv[1])
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def send(self, body, code=200):
        data = body.encode()
        self.send_response(code)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
    def do_GET(self):
        parsed = urllib.parse.urlsplit(self.path)
        path = parsed.path
        if path == "/health": self.send("ok")
        elif path == "/hang":
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", "100000")
            self.end_headers()
            self.wfile.write(b"<html><body><h1>never finishes</h1>")
            self.wfile.flush()
            time.sleep(120)
        elif path == "/page2.html":
            self.send('<html><head><title>Page Two</title></head><body><h1>Page two</h1><button id="safe" onclick="document.getElementById(\'safe\').textContent=\'safe clicked\'">Safe</button></body></html>')
        elif path == "/form.html":
            self.send('<html><head><title>Form</title></head><body><h1>Form</h1><form id="form" action="/submitted" method="get"><label for="name">Name</label><input id="name" name="name"><label for="note">Note</label><input id="note" name="note" value="old"><button id="submit" type="submit">Submit</button></form></body></html>')
        elif path == "/submitted":
            query = urllib.parse.parse_qs(parsed.query)
            name = query.get("name", [""])[0]
            note = query.get("note", [""])[0]
            self.send('<html><head><title>Submitted</title></head><body><h1>Submitted</h1><p id="result">' + html.escape(name) + '</p><p id="note">' + html.escape(note) + '</p></body></html>')
        elif path == "/covered.html":
            self.send('<html><head><title>Covered</title></head><body><button id="covered" onclick="document.getElementById(\'covered\').textContent=\'clicked\'">Covered</button><div style="position:fixed;inset:0;background:rgba(0,0,0,0.01);z-index:10"></div></body></html>')
        elif path == "/long.html":
            self.send('<html><head><title>Long</title></head><body><div style="height:3000px">spacer</div><button id="far" onclick="document.title=\'Far clicked\'">Far button</button></body></html>')
        elif path == "/password.html":
            self.send('<html><head><title>Password</title></head><body><form><label for="plain">Plain</label><input id="plain" name="plain" value="shown"><label for="pw">Password</label><input id="pw" name="pw" type="password" value="s3cr3t-pw"></form></body></html>')
        elif path == "/alert.html":
            self.send('<html><head><title>Alert</title></head><body><button id="alert" onclick="alert(\'hi\')">Alert</button></body></html>')
        elif path == "/cookie.html":
            self.send('<html><head><title>Cookie</title></head><body><h1>Cookie page</h1></body></html>')
        else:
            self.send('<html><head><title>Page One</title></head><body><h1>Page one</h1><a id="link2" href="/page2.html">Page Two</a><input id="field" value=""><button id="go" onclick="document.getElementById(\'out\').textContent=\'clicked\'">Go</button><div id="out"></div></body></html>')
class S(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
S(("127.0.0.1", PORT), H).serve_forever()
"#;

fn base() -> String {
    format!("http://127.0.0.1:{PORT}")
}

async fn upload_and_start_server(raw: &SpacesdClient) {
    raw.upload(
        SERVER_PATH,
        SERVER_PY,
        UploadOptions {
            create_parents: true,
            run_as: Some("cua".to_string()),
            ..Default::default()
        },
    )
    .await
    .expect("upload test server");
    start_server(raw).await;
}

async fn server_healthy(raw: &SpacesdClient) -> bool {
    let probe = format!(
        "import urllib.request; print(urllib.request.urlopen('http://127.0.0.1:{PORT}/health', timeout=1).status)"
    );
    raw.run(
        CuaCommand::new("python3")
            .arg("-c")
            .arg(probe)
            .timeout(Duration::from_secs(3)),
    )
    .await
    .is_ok_and(|output| output.success())
}

async fn start_server(raw: &SpacesdClient) {
    if server_healthy(raw).await {
        return;
    }
    let handle = raw
        .spawn(
            CuaCommand::new("python3")
                .arg("-u")
                .arg(SERVER_PATH)
                .arg(PORT.to_string()),
        )
        .await
        .expect("spawn test server");
    drop(handle);
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if server_healthy(raw).await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("test server did not become healthy");
}

async fn create_space(deploy: &Deploy, name: &str) -> SpaceId {
    let created = tools::op(
        deploy.port,
        &deploy.operator,
        "POST",
        "/v1/operator/spaces",
        json!({"name": name, "workspace": null}),
    )
    .await;
    assert_eq!(created.status, 200, "create: {}", created.text());
    let id = SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("id");
    wait_space(deploy, id, "running").await;
    id
}

async fn exec_text(deploy: &Deploy, id: SpaceId, command: &str) -> String {
    let result = tool_ok(deploy, id, "exec", json!({"command": command})).await;
    assert_eq!(result["exitCode"], 0, "exec {command}: {result}");
    result["stdout"].as_str().unwrap_or("").to_string()
}

async fn exec_ok(raw: &SpacesdClient, command: &str) -> bool {
    raw.run(CuaCommand::shell(command).timeout(Duration::from_secs(5)))
        .await
        .is_ok_and(|output| output.success())
}

async fn chromium_count(deploy: &Deploy, id: SpaceId) -> usize {
    let text = exec_text(
        deploy,
        id,
        "ps -eo args | grep -- '--[r]emote-debugging-port=0' | grep -v -- '--type=' | grep -v '^python3 ' | wc -l",
    )
    .await;
    text.trim().parse().unwrap_or(0)
}

async fn chromium_sessions(deploy: &Deploy, id: SpaceId) -> (usize, usize) {
    let text = exec_text(
        deploy,
        id,
        "ps -eo pid=,sid=,args= | grep -- '--[r]emote-debugging-port=0' | grep -v -- '--type=' || true",
    )
    .await;
    let mut mains = 0;
    let mut leaders = 0;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(pid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let Some(sid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let Some(program) = parts.next() else {
            continue;
        };
        if program == "python3" || program.ends_with("/python3") {
            continue;
        }
        mains += 1;
        if sid == pid {
            leaders += 1;
        }
    }
    (mains, leaders)
}

fn listening_ports() -> BTreeSet<String> {
    let pid = std::process::id().to_string();
    let output = Command::new("lsof")
        .args(["-nP", "-a", "-p", &pid, "-iTCP", "-sTCP:LISTEN"])
        .output()
        .expect("run lsof");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().nth(8).map(str::to_string))
        .collect()
}

fn valid_tab_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
}

async fn focus_chromium(deploy: &Deploy, id: SpaceId) {
    let windows = tool_ok(deploy, id, "list_windows", json!({})).await;
    let window = windows
        .as_array()
        .and_then(|list| {
            list.iter().find(|window| {
                let title = window["title"].as_str().unwrap_or("").to_ascii_lowercase();
                let app = window["app"].as_str().unwrap_or("").to_ascii_lowercase();
                title.contains("chromium") || app.contains("chromium")
            })
        })
        .cloned()
        .expect("chromium window");
    let window_id = window["windowId"].as_str().expect("windowId").to_string();
    tool_ok(deploy, id, "focus_window", json!({"windowId": window_id})).await;
}

async fn open_tab(deploy: &Deploy, id: SpaceId, url: &str, new_tab: bool) -> Value {
    tool_ok(
        deploy,
        id,
        "browser_open",
        json!({"url": url, "newTab": new_tab}),
    )
    .await
}

fn spawn_open(
    deploy: &Deploy,
    id: SpaceId,
    url: &str,
) -> tokio::task::JoinHandle<crate::http::Response> {
    let port = deploy.port;
    let headers = crate::http::headers(port, &deploy.agent);
    let payload = json!({
        "space": {"id": id.to_string()},
        "agent": serde_json::from_str::<Value>(tools::AGENT).expect("agent"),
        "args": {"url": url, "newTab": true},
    })
    .to_string();
    tokio::spawn(async move {
        crate::http::request(
            port,
            "POST",
            "/v1/agent/tools/browser_open",
            &headers,
            payload.as_bytes(),
        )
        .await
    })
}

async fn evaluate(deploy: &Deploy, id: SpaceId, tab_id: &str, script: &str) -> Value {
    tool_ok(
        deploy,
        id,
        "browser_eval",
        json!({"tabId": tab_id, "script": script}),
    )
    .await
}

async fn tool_error(response: &crate::http::Response, status: u16, code: &str, message: &str) {
    assert_eq!(response.status, status, "body: {}", response.text());
    assert_eq!(
        response.json(),
        json!({"error": {"code": code, "message": message}}),
        "body: {}",
        response.text()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_browser_tools_work_on_a_real_desktop() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let limits = Limits {
            memory_mb: 2048,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let id = create_space(&deploy, "Live Browser").await;
        let raw = env.backend.connect(id).await.expect("connect desktop");
        upload_and_start_server(&raw).await;
        let base = base();

        let state = tool_ok(&deploy, id, "browser_state", json!({})).await;
        assert_eq!(state, json!({"tabs": [], "page": null}));
        assert_eq!(chromium_count(&deploy, id).await, 0, "no browser before first open");
        let before_ports = listening_ports();

        let holder = raw
            .spawn(CuaCommand::new("python3").arg("-c").arg(LOCK_HOLDER))
            .await
            .expect("spawn lock holder");
        drop(holder);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !exec_ok(&raw, "test -f /tmp/pasokon-lock-held").await {
            assert!(Instant::now() < deadline, "lock holder never acquired the lock");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let started = Instant::now();
        let first_task = spawn_open(&deploy, id, &format!("{base}/"));
        let second_task = spawn_open(&deploy, id, &format!("{base}/page2.html"));
        tokio::time::sleep(Duration::from_millis(1000)).await;
        assert!(
            chromium_count(&deploy, id).await == 0,
            "the browser must wait for the profile lock"
        );
        let port_file = exec_text(
            &deploy,
            id,
            "ls /home/cua/.pasokon/browser/DevToolsActivePort 2>/dev/null || true",
        )
        .await;
        assert!(
            port_file.trim().is_empty(),
            "no port file while the profile lock is held: {port_file}"
        );
        let first = first_task.await.expect("first open task");
        let second = second_task.await.expect("second open task");
        let elapsed = started.elapsed();
        assert_eq!(first.status, 200, "first open: {}", first.text());
        assert_eq!(second.status, 200, "second open: {}", second.text());
        assert!(
            elapsed >= Duration::from_millis(1200),
            "both opens waited for the profile lock: {elapsed:?}"
        );
        let first = first.json()["result"].clone();
        let second = second.json()["result"].clone();
        assert!(valid_tab_id(first["tabId"].as_str().unwrap_or("")));
        assert!(valid_tab_id(second["tabId"].as_str().unwrap_or("")));
        assert_ne!(first["tabId"], second["tabId"]);
        assert_eq!(chromium_count(&deploy, id).await, 1, "one chromium browser");
        assert_eq!(
            chromium_sessions(&deploy, id).await,
            (1, 1),
            "chromium runs in its own session"
        );
        let after_ports = listening_ports();
        let added: Vec<String> = after_ports.difference(&before_ports).cloned().collect();
        assert!(added.is_empty(), "new Mac listening ports: {added:?}");

        let port_text = exec_text(
            &deploy,
            id,
            "head -n 1 /home/cua/.pasokon/browser/DevToolsActivePort",
        )
        .await;
        let devtools_port: u16 = port_text.trim().parse().expect("devtools port");
        let ss = exec_text(&deploy, id, "ss -ltn").await;
        let loopback = format!("127.0.0.1:{devtools_port}");
        assert!(ss.lines().any(|line| line.contains(&loopback)), "ss: {ss}");
        for line in ss.lines().filter(|line| line.contains(&devtools_port.to_string())) {
            assert!(line.contains(&loopback), "not desktop loopback only: {line}");
        }
        assert!(
            !after_ports.iter().any(|addr| addr.ends_with(&format!(":{devtools_port}"))),
            "browser port must not listen on this Mac: {after_ports:?}"
        );

        let page = open_tab(&deploy, id, &format!("{base}/"), false).await;
        let tab = page["tabId"].as_str().expect("tabId").to_string();
        assert_eq!(page["title"], "Page One");
        assert_eq!(page["loading"], false);
        let state = tool_ok(&deploy, id, "browser_state", json!({"tabId": tab})).await;
        assert_eq!(state["page"]["title"], "Page One");
        assert!(state["page"]["text"].as_str().unwrap_or("").contains("Page one"));
        let elements = state["page"]["elements"].as_array().expect("elements");
        assert!(elements.iter().any(|el| el["selector"] == "#go" && el["role"] == "button"));
        assert!(elements.iter().any(|el| el["selector"] == "#field" && el["role"] == "textbox"));
        assert!(state["tabs"].as_array().expect("tabs").iter().any(|item| item["tabId"] == tab));
        for element in elements {
            let selector = element["selector"].as_str().expect("selector");
            let count = evaluate(
                &deploy,
                id,
                &tab,
                &format!("document.querySelectorAll({}).length", json!(selector)),
            )
            .await;
            assert_eq!(count["value"], 1, "selector finds one element: {selector}");
        }
        let clicked = tool_ok(&deploy, id, "browser_click", json!({"tabId": tab, "selector": "#go"})).await;
        assert!(clicked["x"].is_number() && clicked["y"].is_number());
        let out = evaluate(&deploy, id, &tab, "document.getElementById('out').textContent").await;
        assert_eq!(out["value"], "clicked");
        let xy = tool_ok(&deploy, id, "browser_click", json!({"tabId": tab, "x": 10.5, "y": 12.5})).await;
        assert_eq!(xy, json!({"x": 10.5, "y": 12.5}));
        let thrown = tool_ok(
            &deploy,
            id,
            "browser_eval",
            json!({"tabId": tab, "script": "(() => { throw new Error('boom live'); })()"}),
        )
        .await;
        assert!(thrown.get("value").is_none());
        let error = thrown["error"].as_str().expect("script error");
        assert!(error.contains("boom live"), "{thrown}");

        let form = open_tab(&deploy, id, &format!("{base}/form.html"), false).await;
        let form_tab = form["tabId"].as_str().expect("form tab").to_string();
        tool_ok(
            &deploy,
            id,
            "browser_type",
            json!({"tabId": form_tab, "selector": "#name", "text": "Grüße 😀"}),
        )
        .await;
        let name_value = evaluate(&deploy, id, &form_tab, "document.querySelector('#name').value").await;
        assert_eq!(name_value["value"], "Grüße 😀");
        tool_ok(
            &deploy,
            id,
            "browser_type",
            json!({"tabId": form_tab, "selector": "#note", "text": "new note", "clear": true}),
        )
        .await;
        let note_value = evaluate(&deploy, id, &form_tab, "document.querySelector('#note').value").await;
        assert_eq!(note_value["value"], "new note");
        tool_ok(
            &deploy,
            id,
            "browser_type",
            json!({"tabId": form_tab, "selector": "#name", "text": "Grüße 😀", "clear": true, "submit": true}),
        )
        .await;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let state = tool_ok(&deploy, id, "browser_state", json!({"tabId": form_tab})).await;
            if state["page"]["url"].as_str().unwrap_or("").contains("/submitted") {
                break;
            }
            assert!(Instant::now() < deadline, "form did not submit: {state}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let result = evaluate(&deploy, id, &form_tab, "document.getElementById('result').textContent").await;
        assert_eq!(result["value"], "Grüße 😀");

        let covered = open_tab(&deploy, id, &format!("{base}/covered.html"), false).await;
        let covered_tab = covered["tabId"].as_str().expect("covered tab").to_string();
        let response = tool(
            &deploy,
            id,
            "browser_click",
            json!({"tabId": covered_tab, "selector": "#covered"}),
        )
        .await;
        tool_error(&response, 400, "invalid_input", "Something covers that element.").await;

        let long = open_tab(&deploy, id, &format!("{base}/long.html"), false).await;
        let long_tab = long["tabId"].as_str().expect("long tab").to_string();
        let height = evaluate(&deploy, id, &long_tab, "window.innerHeight").await;
        let inner_height = height["value"].as_f64().expect("innerHeight");
        let state = tool_ok(&deploy, id, "browser_state", json!({"tabId": long_tab})).await;
        let far = state["page"]["elements"]
            .as_array()
            .and_then(|list| list.iter().find(|el| el["selector"] == "#far"))
            .cloned()
            .expect("far element");
        assert!(far["y"].as_f64().expect("y") > inner_height, "far element starts below fold: {far}");
        let clicked = tool_ok(&deploy, id, "browser_click", json!({"tabId": long_tab, "selector": "#far"})).await;
        let y = clicked["y"].as_f64().expect("click y");
        assert!(y >= 0.0 && y <= inner_height, "click scrolls into view: {clicked}");
        let title = evaluate(&deploy, id, &long_tab, "document.title").await;
        assert_eq!(title["value"], "Far clicked");

        let password = open_tab(&deploy, id, &format!("{base}/password.html"), false).await;
        let password_tab = password["tabId"].as_str().expect("password tab").to_string();
        let state = tool_ok(&deploy, id, "browser_state", json!({"tabId": password_tab})).await;
        assert!(!serde_json::to_string(&state).unwrap().contains("s3cr3t-pw"));
        let pw = state["page"]["elements"]
            .as_array()
            .and_then(|list| list.iter().find(|el| el["selector"] == "#pw"))
            .cloned()
            .expect("password element");
        assert_eq!(pw["role"], "password");
        assert!(pw["value"].is_null());

        let page2 = open_tab(&deploy, id, &format!("{base}/page2.html"), true).await;
        let page2_tab = page2["tabId"].as_str().expect("page2 tab").to_string();
        let state = tool_ok(&deploy, id, "browser_state", json!({"tabId": page2_tab})).await;
        assert_eq!(state["page"]["title"], "Page Two");
        assert!(state["tabs"].as_array().unwrap().len() >= 3);
        tool_ok(
            &deploy,
            id,
            "browser_click",
            json!({"tabId": page2_tab, "selector": "#safe"}),
        )
        .await;
        focus_chromium(&deploy, id).await;
        tool_ok(
            &deploy,
            id,
            "press_key",
            json!({"key": "w", "modifiers": ["ctrl"]}),
        )
        .await;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let response = tool(
                &deploy,
                id,
                "browser_state",
                json!({"tabId": page2_tab}),
            )
            .await;
            if response.status == 400 {
                tool_error(&response, 400, "invalid_input", "That tab is not open any more.").await;
                break;
            }
            assert!(Instant::now() < deadline, "tab was not closed by Ctrl+W");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let state = tool_ok(&deploy, id, "browser_state", json!({})).await;
        assert!(!state["tabs"].as_array().unwrap().iter().any(|item| item["tabId"] == page2_tab));

        let alert = open_tab(&deploy, id, &format!("{base}/alert.html"), false).await;
        let alert_tab = alert["tabId"].as_str().expect("alert tab").to_string();
        let click = tool(
            &deploy,
            id,
            "browser_click",
            json!({"tabId": alert_tab, "selector": "#alert"}),
        )
        .await;
        if click.status != 200 {
            tool_error(&click, 500, "backend_failed", "The page does not answer. It may show a dialog: take a screenshot.").await;
        }
        let started = Instant::now();
        let response = tool(&deploy, id, "browser_state", json!({"tabId": alert_tab})).await;
        let elapsed = started.elapsed();
        tool_error(
            &response,
            500,
            "backend_failed",
            "The page does not answer. It may show a dialog: take a screenshot.",
        )
        .await;
        assert!(elapsed >= Duration::from_secs(4), "waited for the page: {elapsed:?}");
        focus_chromium(&deploy, id).await;
        tool_ok(&deploy, id, "press_key", json!({"key": "enter"})).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let response = tool(&deploy, id, "browser_state", json!({"tabId": alert_tab})).await;
        if response.status != 200 {
            focus_chromium(&deploy, id).await;
            tool_ok(&deploy, id, "press_key", json!({"key": "escape"})).await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            let state = tool_ok(&deploy, id, "browser_state", json!({"tabId": alert_tab})).await;
            assert_eq!(state["page"]["title"], "Alert");
        }
        let sum = evaluate(&deploy, id, &alert_tab, "1 + 1").await;
        assert_eq!(sum["value"], 2);

        let started = Instant::now();
        let hanging = open_tab(&deploy, id, &format!("{base}/hang"), true).await;
        let elapsed = started.elapsed();
        assert_eq!(hanging["loading"], true);
        assert!(elapsed < Duration::from_secs(15), "open waited at most 10s: {elapsed:?}");

        let slow = open_tab(&deploy, id, &format!("{base}/page2.html"), true).await;
        let slow_tab = slow["tabId"].as_str().expect("slow tab").to_string();
        let other = open_tab(&deploy, id, &format!("{base}/"), true).await;
        let other_tab = other["tabId"].as_str().expect("other tab").to_string();
        let started = Instant::now();
        let response = tool(
            &deploy,
            id,
            "browser_eval",
            json!({"tabId": slow_tab, "script": "while (true) {}"}),
        )
        .await;
        let elapsed = started.elapsed();
        tool_error(
            &response,
            500,
            "backend_failed",
            "The page does not answer. It may show a dialog: take a screenshot.",
        )
        .await;
        assert!(elapsed >= Duration::from_secs(9), "eval waited 10s: {elapsed:?}");
        let alive = evaluate(&deploy, id, &other_tab, "1 + 1").await;
        assert_eq!(alive["value"], 2);

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}

async fn open_cookie_page(deploy: &Deploy, id: SpaceId) -> String {
    let open = open_tab(deploy, id, &format!("{}/cookie.html", base()), false).await;
    let tab = open["tabId"].as_str().expect("cookie tab").to_string();
    let cookies = evaluate(
        deploy,
        id,
        &tab,
        "document.cookie='pasokon_login=kept_login; max-age=31536000; path=/'; document.cookie='pasokon_session=kept_session; path=/'; document.cookie",
    )
    .await;
    let text = cookies["value"].as_str().expect("cookie string");
    assert!(text.contains("pasokon_login=kept_login"), "{text}");
    assert!(text.contains("pasokon_session=kept_session"), "{text}");
    tab
}

async fn assert_cookies(deploy: &Deploy, id: SpaceId, tab: &str, session: bool) {
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": tab})).await;
    assert_eq!(state["page"]["title"], "Cookie");
    assert!(
        state["page"]["url"]
            .as_str()
            .unwrap_or("")
            .ends_with("/cookie.html")
    );
    let cookies = evaluate(deploy, id, tab, "document.cookie").await;
    let text = cookies["value"].as_str().expect("cookie string");
    assert!(text.contains("pasokon_login=kept_login"), "{text}");
    if session {
        assert!(text.contains("pasokon_session=kept_session"), "{text}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_browser_cookies_survive_take_pause_and_stop() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let limits = Limits {
            memory_mb: 2048,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let id = create_space(&deploy, "Live Browser Cookies").await;
        let raw = env.backend.connect(id).await.expect("connect desktop");
        upload_and_start_server(&raw).await;
        let tab = open_cookie_page(&deploy, id).await;

        let take = tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/take"),
            json!({}),
        )
        .await;
        assert_eq!(take.status, 200, "take: {}", take.text());
        let epoch = take.json()["lease"]["epoch"].as_u64().expect("epoch");
        tokio::time::sleep(Duration::from_secs(370)).await;
        let hand_back = tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            json!({"epoch": epoch, "note": ""}),
        )
        .await;
        assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
        assert_cookies(&deploy, id, &tab, true).await;

        hub.pause(id, false)
            .await
            .expect("pause")
            .wait()
            .await
            .expect("paused");
        hub.start(id)
            .await
            .expect("start")
            .wait()
            .await
            .expect("started");
        assert_cookies(&deploy, id, &tab, true).await;

        hub.stop(id)
            .await
            .expect("stop")
            .wait()
            .await
            .expect("stopped");
        hub.start(id)
            .await
            .expect("start")
            .wait()
            .await
            .expect("started");
        let raw = env.backend.connect(id).await.expect("connect after stop");
        start_server(&raw).await;
        let open = open_tab(&deploy, id, &format!("{}/cookie.html", base()), false).await;
        let new_tab = open["tabId"].as_str().expect("new cookie tab").to_string();
        let cookies = evaluate(&deploy, id, &new_tab, "document.cookie").await;
        let text = cookies["value"].as_str().expect("cookie string");
        assert!(text.contains("pasokon_login=kept_login"), "{text}");

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
