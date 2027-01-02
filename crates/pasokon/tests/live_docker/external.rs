use std::path::PathBuf;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use futures_util::{SinkExt, StreamExt};
use pasokon::backend::SpaceBackend;
use pasokon_core::{Limits, SpaceId};
use prost::Message as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_util::sync::CancellationToken;

use crate::setup;
use crate::tools::{op, start_daemon, wait_space};
use crate::viewer_support::{form_log, form_window, wait_entry};

const HASHES: [(&str, &str); 4] = [
    (
        "index.css",
        "e4753e6ac86c2142a1912b79823c5edb2149dde8a69272d899df2b7713da921b",
    ),
    (
        "viewer.js",
        "229d32911abfe67e754a94f45ac78efa0c69d119f83b9b74f127f3287f78d855",
    ),
    (
        "audioWorklet.js",
        "055d517c0328fdfe6899dfa502ca7e60fd750e02adca860f500a85d97769fe4f",
    ),
    (
        "captureWorklet.js",
        "9cdafdbe7bb59622a9d0cdd63bfd4d9e87644c65210a9b7050e80aef2c4062b0",
    ),
];

const OUR_INDEX: &str = include_str!("../../src/daemon/server/external/page/index.html");
const OUR_SCRIPT: &str = include_str!("../../src/daemon/server/external/page/pasokon.js");
const STUB_CSS: &[u8] = b"/* pasokon test viewer */\n";
const STUB_VIEWER_JS: &[u8] = b"// pasokon test viewer\n";

struct Page {
    sid: String,
    key: String,
}

fn frame(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8];
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

fn first_data(body: &[u8]) -> Option<&[u8]> {
    let mut rest = body;
    while rest.len() >= 5 {
        let flags = rest[0];
        let len = u32::from_be_bytes([rest[1], rest[2], rest[3], rest[4]]) as usize;
        let end = 5usize.checked_add(len)?;
        if rest.len() < end {
            return None;
        }
        if flags & 0x80 == 0 {
            return Some(&rest[5..end]);
        }
        rest = &rest[end..];
    }
    None
}

fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}

async fn open_page(port: u16, operator: &str, id: SpaceId) -> Page {
    let response = op(
        port,
        operator,
        "POST",
        &format!("/v1/operator/spaces/{id}/external"),
        json!({}),
    )
    .await;
    assert_eq!(response.status, 200, "external: {}", response.text());
    let url = response.json()["url"].as_str().expect("url").to_string();
    let prefix = format!("http://127.0.0.1:{port}/");
    let path = url.strip_prefix(&prefix).expect("daemon url");
    let host = format!("127.0.0.1:{port}");
    let response = crate::http::request(
        port,
        "GET",
        &format!("/{path}"),
        &[("Host".to_string(), host)],
        b"",
    )
    .await;
    assert_eq!(response.status, 303, "open: {}", response.text());
    let location = response.header("location").expect("location").to_string();
    let (path, fragment) = location.split_once('#').expect("fragment");
    let sid = path
        .strip_prefix("/x/")
        .and_then(|rest| rest.strip_suffix("/viewer/"))
        .expect("sid")
        .to_string();
    let key = fragment
        .split('&')
        .find_map(|pair| pair.strip_prefix("ticket="))
        .expect("ticket")
        .to_string();
    Page { sid, key }
}

async fn page_call(port: u16, page: &Page, call_path: &str, body: &[u8]) -> crate::http::Response {
    let host = format!("127.0.0.1:{port}");
    let headers = vec![
        ("Host".to_string(), host.clone()),
        ("Origin".to_string(), format!("http://{host}")),
        (
            "x-cua-env-authorization".to_string(),
            format!("Bearer {}", page.key),
        ),
        (
            "content-type".to_string(),
            "application/grpc-web+proto".to_string(),
        ),
    ];
    crate::http::request(
        port,
        "POST",
        &format!("/x/{}{}", page.sid, call_path),
        &headers,
        body,
    )
    .await
}

async fn open_control_media(port: u16, page: &Page) -> pb::OpenMediaResponse {
    let request = pb::OpenMediaRequest {
        target: Some(pb::MediaTarget {
            target: Some(pb::media_target::Target::DisplayId("primary".into())),
        }),
        codecs: vec![pb::MediaCodec::H264 as i32],
        max_fps: 15,
        max_dimension: 960,
        policy: pb::SessionPolicy::AllowActivation as i32,
        ..Default::default()
    };
    let open = page_call(
        port,
        page,
        "/cua.env.v1.StreamService/OpenMedia",
        &frame(&request.encode_to_vec()),
    )
    .await;
    assert_eq!(open.status, 200, "OpenMedia: {}", open.text());
    let payload = first_data(&open.body).expect("OpenMedia data frame");
    let media = pb::OpenMediaResponse::decode(payload).expect("decode OpenMediaResponse");
    assert!(!media.media_session_id.is_empty());
    assert!(media.ws_path.contains("ticket="));
    media
}

async fn connect_media(
    port: u16,
    page: &Page,
    ticket: &str,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let url = format!("ws://127.0.0.1:{port}/x/{}/media?ticket={ticket}", page.sid);
    let mut request = url.as_str().into_client_request().expect("ws request");
    request.headers_mut().insert(
        "Origin",
        format!("http://127.0.0.1:{port}").parse().unwrap(),
    );
    request
        .headers_mut()
        .insert("Sec-WebSocket-Protocol", "rcdp.v2".parse().unwrap());
    tokio_tungstenite::connect_async(request)
        .await
        .expect("connect media")
        .0
}

async fn send_input(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    session_id: &str,
    first_sequence: u64,
    events: Value,
) {
    let batch = json!({
        "type": "interactive_input",
        "payload": {
            "session_id": session_id,
            "first_sequence": first_sequence,
            "events": events,
        }
    });
    socket
        .send(Message::Text(batch.to_string().into()))
        .await
        .expect("send input");
}

async fn first_video_packet(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "no video packet arrived");
        let message = tokio::time::timeout(left, socket.next())
            .await
            .expect("video timeout")
            .expect("socket ended")
            .expect("socket error");
        if let Message::Binary(bytes) = message
            && bytes.len() >= 8
        {
            let header_len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
            let payload_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
            let header_end = 8usize.checked_add(header_len).expect("header end");
            let payload_end = header_end.checked_add(payload_len).expect("payload end");
            if bytes.len() >= payload_end && payload_len > 0 {
                let header: Value =
                    serde_json::from_slice(&bytes[8..header_end]).expect("packet header");
                if header["direction"] == "video" && header["message"]["codec"] == "h264" {
                    return;
                }
            }
        }
    }
}

async fn last_entry(raw: &cua_spacesd_client::SpacesdClient) -> String {
    form_log(raw)
        .await
        .iter()
        .rev()
        .find(|event| event["type"] == "entry_changed")
        .and_then(|event| event["text"].as_str())
        .unwrap_or("")
        .to_string()
}

async fn wait_entry_longer_than(raw: &cua_spacesd_client::SpacesdClient, base: &str) {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let text = last_entry(raw).await;
        if text.starts_with(base) && text.len() > base.len() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "entry stayed {text:?}, expected the held key to repeat"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn take_epoch(port: u16, operator: &str, id: SpaceId) -> u64 {
    let response = op(
        port,
        operator,
        "POST",
        &format!("/v1/operator/spaces/{id}/take"),
        json!({}),
    )
    .await;
    assert_eq!(response.status, 200, "take: {}", response.text());
    response.json()["lease"]["epoch"].as_u64().expect("epoch")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_external_viewer_works() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, _hub, _server) =
            start_daemon(&env.backend, &temp.path().join("state.json"), limits).await;
        let created = op(
            deploy.port,
            &deploy.operator,
            "POST",
            "/v1/operator/spaces",
            json!({"name": "Live External", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let id = SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("id");
        wait_space(&deploy, id, "running").await;
        let raw = env.backend.connect(id).await.expect("connect");
        let started = raw
            .run(
                cua_spacesd_client::Command::new("cua-fixtures")
                    .arg("start")
                    .arg("form")
                    .timeout(Duration::from_secs(20)),
            )
            .await
            .expect("fixture");
        assert!(
            started.success(),
            "fixture failed: {} {}",
            started.stdout_str(),
            started.stderr_str()
        );
        let _ = form_window(&raw).await;

        let epoch = take_epoch(deploy.port, &deploy.operator, id).await;
        let page = open_page(deploy.port, &deploy.operator, id).await;
        let host = format!("127.0.0.1:{}", deploy.port);
        for (name, expected) in [
            ("", OUR_INDEX),
            ("index.html", OUR_INDEX),
            ("pasokon.js", OUR_SCRIPT),
        ] {
            let response = crate::http::request(
                deploy.port,
                "GET",
                &format!("/x/{}/viewer/{name}", page.sid),
                &[("Host".to_string(), host.clone())],
                b"",
            )
            .await;
            assert_eq!(response.status, 200, "{name}: {}", response.text());
            assert_eq!(response.body, expected.as_bytes(), "{name} body");
        }
        for (name, expected) in HASHES {
            let response = crate::http::request(
                deploy.port,
                "GET",
                &format!("/x/{}/viewer/{name}", page.sid),
                &[("Host".to_string(), host.clone())],
                b"",
            )
            .await;
            assert_eq!(response.status, 200, "{name}: {}", response.text());
            assert_eq!(sha256_hex(&response.body), expected, "{name} hash");
        }

        let media = open_control_media(deploy.port, &page).await;
        let ticket = media.ticket.clone();
        let mut socket = connect_media(deploy.port, &page, &ticket).await;
        first_video_packet(&mut socket).await;

        let displays = raw.displays().await.expect("displays");
        let bounds = displays
            .iter()
            .find(|display| display.primary)
            .and_then(|display| display.bounds)
            .expect("primary bounds");
        let (width, height) = (bounds.width, bounds.height);
        let (_window, fx, fy) = form_window(&raw).await;
        let x = (fx + 210.0) / width;
        let y = (fy + 30.0) / height;
        let click = json!([
            {"kind":"pointer","phase":"move","button":null,"x_normalized":x,"y_normalized":y,"modifiers":[]},
            {"kind":"pointer","phase":"down","button":"left","x_normalized":x,"y_normalized":y,"modifiers":[]},
            {"kind":"pointer","phase":"up","button":"left","x_normalized":x,"y_normalized":y,"modifiers":[]},
        ]);
        send_input(&mut socket, &media.media_session_id, 1, click).await;
        send_input(
            &mut socket,
            &media.media_session_id,
            4,
            json!([{"kind":"text_commit","text":"hello live"}]),
        )
        .await;
        wait_entry(&raw, "hello live").await;

        send_input(
            &mut socket,
            &media.media_session_id,
            5,
            json!([{"kind":"key","key":"x","state":"down","modifiers":[],"repeat":false}]),
        )
        .await;
        wait_entry_longer_than(&raw, "hello live").await;

        let hand_back = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            json!({"epoch": epoch, "note": ""}),
        )
        .await;
        assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
        assert_eq!(hand_back.json()["lease"]["owner"], "agent");

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "socket stayed open after hand back");
            match tokio::time::timeout(left, socket.next()).await {
                Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => break,
                Ok(Some(Ok(_))) => continue,
                Err(_) => panic!("socket stayed open after hand back"),
            }
        }

        tokio::time::sleep(Duration::from_millis(300)).await;
        let stable = last_entry(&raw).await;
        tokio::time::sleep(Duration::from_millis(800)).await;
        let later = last_entry(&raw).await;
        assert_eq!(stable, later, "a held key kept repeating after hand back");

        let space_ws = raw.endpoint().ws_url(&format!("/media?ticket={ticket}"));
        let refused = tokio_tungstenite::connect_async(space_ws.as_str()).await;
        if let Ok((mut socket, _)) = refused {
            let _ = socket.close(None).await;
            panic!("media ticket was still accepted after hand back");
        }

        let base = last_entry(&raw).await;
        let epoch = take_epoch(deploy.port, &deploy.operator, id).await;
        let page = open_page(deploy.port, &deploy.operator, id).await;
        let media = open_control_media(deploy.port, &page).await;
        let mut socket = connect_media(deploy.port, &page, &media.ticket).await;
        first_video_packet(&mut socket).await;
        send_input(
            &mut socket,
            &media.media_session_id,
            1,
            json!([{"kind":"text_commit","text":"one"}]),
        )
        .await;
        let noted = Instant::now();
        wait_entry(&raw, &format!("{base}one")).await;

        let hand_back = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            json!({"epoch": epoch, "note": ""}),
        )
        .await;
        assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
        assert_eq!(hand_back.json()["lease"]["owner"], "agent");

        let epoch = take_epoch(deploy.port, &deploy.operator, id).await;
        let page = open_page(deploy.port, &deploy.operator, id).await;
        let media = open_control_media(deploy.port, &page).await;
        let mut socket = connect_media(deploy.port, &page, &media.ticket).await;
        first_video_packet(&mut socket).await;
        assert!(
            noted.elapsed() < Duration::from_secs(4),
            "too slow to prove anything about Cua's 5 s hold"
        );
        send_input(
            &mut socket,
            &media.media_session_id,
            1,
            json!([{"kind":"text_commit","text":"two"}]),
        )
        .await;
        wait_entry(&raw, &format!("{base}onetwo")).await;

        let hand_back = op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            json!({"epoch": epoch, "note": ""}),
        )
        .await;
        assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
        assert_eq!(hand_back.json()["lease"]["owner"], "agent");

        let epoch = take_epoch(deploy.port, &deploy.operator, id).await;
        let page = open_page(deploy.port, &deploy.operator, id).await;
        let url = format!(
            "http://127.0.0.1:{}/x/{}/viewer/#ticket={}&clipboard=0&audio=off",
            deploy.port, page.sid, page.key
        );
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/live_docker/external_chrome.mjs");
        run_chrome(deploy.port, &deploy.operator, id, epoch, &url, &script).await;
        run_failed_fetch_chrome(&script).await;
    })
    .await;
}

struct ChromeRun {
    child: tokio::process::Child,
    lines: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    stderr: tokio::task::JoinHandle<String>,
}

async fn start_chrome(
    script: &std::path::Path,
    url: &str,
    mode: &str,
) -> Option<(ChromeRun, String)> {
    let mut child = match tokio::process::Command::new("node")
        .arg(script)
        .arg(url)
        .arg(mode)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => {
            println!("node is not here; skipping the Chrome external viewer check");
            return None;
        }
    };
    let stdout = child.stdout.take().expect("stdout");
    let stderr_pipe = child.stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut text = String::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_string(&mut text).await;
        }
        text
    });
    let mut lines = BufReader::new(stdout).lines();
    let first = tokio::time::timeout(Duration::from_secs(25), lines.next_line())
        .await
        .expect("Chrome script first line timeout")
        .expect("Chrome script read")
        .unwrap_or_default();
    if first.starts_with("SKIP") {
        println!("{first}");
        let _ = child.wait().await;
        let _ = stderr_task.await;
        return None;
    }
    Some((
        ChromeRun {
            child,
            lines,
            stderr: stderr_task,
        },
        first,
    ))
}

async fn assert_chrome_ok(mut run: ChromeRun, mut rest: String, label: &str) {
    let tail = tokio::time::timeout(Duration::from_secs(20), async {
        let mut tail = String::new();
        while let Ok(Some(line)) = run.lines.next_line().await {
            tail.push_str(&line);
            tail.push('\n');
        }
        tail
    })
    .await
    .unwrap_or_default();
    rest.push_str(&tail);
    let output = tokio::time::timeout(Duration::from_secs(20), run.child.wait())
        .await
        .expect("Chrome script wait timeout")
        .expect("Chrome script wait");
    let stderr = run.stderr.await.unwrap_or_default();
    assert!(
        output.success(),
        "{label} Chrome page check failed: status {:?} stdout {rest:?} stderr {stderr:?}",
        output.code()
    );
}

async fn run_chrome(
    port: u16,
    operator: &str,
    id: SpaceId,
    epoch: u64,
    url: &str,
    script: &std::path::Path,
) {
    let Some((run, first)) = start_chrome(script, url, "hand-back").await else {
        return;
    };
    assert_eq!(first, "STREAMING", "Chrome script said: {first}");
    let hand_back = op(
        port,
        operator,
        "POST",
        &format!("/v1/operator/spaces/{id}/hand-back"),
        json!({"epoch": epoch, "note": ""}),
    )
    .await;
    assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
    assert_chrome_ok(run, String::new(), "hand back").await;
}

async fn run_failed_fetch_chrome(script: &std::path::Path) {
    let server = TinyPageServer::start().await;
    let url = format!(
        "http://127.0.0.1:{}/x/{}/viewer/",
        server.port,
        "c".repeat(64)
    );
    let started = start_chrome(script, &url, "failed-fetch").await;
    let Some((run, first)) = started else {
        server.stop().await;
        return;
    };
    assert_eq!(first, "OPEN", "Chrome script said: {first}");
    server.stop().await;
    assert_chrome_ok(run, String::new(), "failed fetch").await;
}

struct TinyPageServer {
    port: u16,
    accept: tokio::task::JoinHandle<()>,
    stop: CancellationToken,
}

impl TinyPageServer {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind tiny page server");
        let port = listener
            .local_addr()
            .expect("tiny page server address")
            .port();
        let stop = CancellationToken::new();
        let accept_stop = stop.clone();
        let accept = tokio::spawn(async move {
            loop {
                let (stream, _) = tokio::select! {
                    biased;
                    _ = accept_stop.cancelled() => return,
                    result = listener.accept() => match result {
                        Ok(pair) => pair,
                        Err(_) => return,
                    },
                };
                let stop = accept_stop.clone();
                tokio::spawn(async move { tiny_page(stream, stop).await });
            }
        });
        Self { port, accept, stop }
    }

    async fn stop(self) {
        self.accept.abort();
        let _ = self.accept.await;
        self.stop.cancel();
    }
}

async fn tiny_page(mut stream: tokio::net::TcpStream, stop: CancellationToken) {
    let Some(request_line) = tiny_request_line(&mut stream).await else {
        return;
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "GET" {
        return;
    }
    let path = target.split('?').next().unwrap_or(target);
    if path.ends_with("/watch") {
        stop.cancelled().await;
        return;
    }
    let (content_type, body): (&str, &[u8]) =
        if path.ends_with("/viewer/") || path.ends_with("/viewer/index.html") {
            ("text/html; charset=utf-8", OUR_INDEX.as_bytes())
        } else if path.ends_with("/viewer/pasokon.js") {
            ("text/javascript; charset=utf-8", OUR_SCRIPT.as_bytes())
        } else if path.ends_with("/viewer/index.css") {
            ("text/css; charset=utf-8", STUB_CSS)
        } else if path.ends_with("/viewer/viewer.js")
            || path.ends_with("/viewer/audioWorklet.js")
            || path.ends_with("/viewer/captureWorklet.js")
        {
            ("text/javascript; charset=utf-8", STUB_VIEWER_JS)
        } else {
            ("text/plain; charset=utf-8", b"not found")
        };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    if stream.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    let _ = stream.write_all(body).await;
    let _ = stream.flush().await;
}

async fn tiny_request_line(stream: &mut tokio::net::TcpStream) -> Option<String> {
    let mut raw = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let count = stream.read(&mut buffer).await.ok()?;
        if count == 0 {
            return None;
        }
        raw.extend_from_slice(&buffer[..count]);
        if let Some(end) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..end]);
            return head.lines().next().map(str::to_string);
        }
        if raw.len() > 16 * 1024 {
            return None;
        }
    }
}
