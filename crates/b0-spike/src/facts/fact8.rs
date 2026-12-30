use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cua_spacesd_client::pb;
use futures_util::StreamExt;
use prost::Message as _;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::common::*;
use crate::facts::maybe_delete;
use crate::proxy::ProxyServer;

fn trim(s: &str, n: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= n {
        s
    } else {
        let mut out: String = s.chars().take(n).collect();
        out.push_str("...");
        out
    }
}

fn open_media_req(policy: i32) -> pb::OpenMediaRequest {
    pb::OpenMediaRequest {
        target: Some(pb::MediaTarget {
            target: Some(pb::media_target::Target::DisplayId("primary".into())),
        }),
        codecs: vec![pb::MediaCodec::H264 as i32],
        max_fps: 12,
        max_dimension: 960,
        policy,
        ..Default::default()
    }
}

async fn grpc_open_media(
    addr: &str,
    prefix: &str,
    ticket: &str,
    policy: i32,
) -> Result<pb::OpenMediaResponse, String> {
    let path = format!("{prefix}/cua.env.v1.StreamService/OpenMedia");
    let resp = grpc_web_call(
        addr,
        &path,
        Some(ticket),
        &open_media_req(policy).encode_to_vec(),
    )
    .await
    .map_err(|e| format!("http: {e}"))?;
    if resp.http_status != 200 {
        return Err(format!(
            "http_status={} grpc={:?}",
            resp.http_status, resp.grpc_message
        ));
    }
    let status = resp.grpc_status.clone().unwrap_or_default();
    let msg = resp.message.ok_or("no grpc-web message")?;
    let decoded = pb::OpenMediaResponse::decode(msg.as_slice()).map_err(|e| e.to_string())?;
    if status != "0" {
        return Err(format!(
            "grpc-status={status} message={:?}",
            resp.grpc_message
        ));
    }
    Ok(decoded)
}

async fn ws_read_until_opened(ws: &mut WsStream) -> Result<Value, String> {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(t.as_str()).map_err(|e| e.to_string())?;
                    let typ = v.get("type").and_then(Value::as_str).unwrap_or("");
                    if typ == "session_opened" {
                        return Ok::<Value, String>(
                            v.get("payload").cloned().unwrap_or(Value::Null),
                        );
                    }
                    if typ == "error" {
                        return Err(v.to_string());
                    }
                }
                Some(Ok(Message::Binary(_))) | Some(Ok(_)) => {}
                Some(Err(e)) => return Err(e.to_string()),
                None => return Err("closed before session_opened".into()),
            }
        }
    })
    .await
    .map_err(|_| "timeout waiting for session_opened".to_string())?
}

async fn wait_video_or_state(
    ws: &mut WsStream,
) -> Result<(String, Option<(u32, u32, usize)>), String> {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Binary(b))) => {
                    if let Ok(f) = parse_binary_video(&b) {
                        return Ok(("video".to_string(), Some((f.width, f.height, f.size))));
                    }
                }
                Some(Ok(Message::Text(_t))) => {
                    return Ok(("text".to_string(), None));
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(e.to_string()),
                None => return Err("closed".into()),
            }
        }
    })
    .await
    .map_err(|_| "timeout waiting for media".to_string())?
}

async fn send_input(ws: &mut WsStream, sid: &str, seq: u64, text: &str) -> Result<(), String> {
    let msg = json!({
        "type": "interactive_input",
        "payload": {
            "session_id": sid,
            "first_sequence": seq,
            "events": [{"kind": "text_commit", "text": text}]
        }
    });
    ws_send_json(ws, &msg).await
}

async fn wait_input_result(
    ws: &mut WsStream,
    through: u64,
) -> Result<(bool, Option<String>), String> {
    tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(t.as_str()).map_err(|e| e.to_string())?;
                    let typ = v.get("type").and_then(Value::as_str).unwrap_or("");
                    if typ == "interactive_input_acknowledgement" {
                        let p = v.get("payload").cloned().unwrap_or(Value::Null);
                        if p.get("through_sequence").and_then(Value::as_u64) == Some(through) {
                            let delivered =
                                p.get("delivered").and_then(Value::as_bool).unwrap_or(false);
                            return Ok((delivered, p.get("error").map(|e| e.to_string())));
                        }
                    }
                    if typ == "error" {
                        return Ok((false, Some(v.to_string())));
                    }
                }
                Some(Ok(Message::Binary(_))) | Some(Ok(_)) => {}
                Some(Err(e)) => return Err(format!("ws error: {e}")),
                None => return Err("closed while waiting for input ack".into()),
            }
        }
    })
    .await
    .map_err(|_| "timeout waiting for input ack".to_string())?
}

async fn form_log(raw: &cua_spacesd_client::SpacesdClient) -> String {
    match raw.download("/tmp/cua-fixtures/form.jsonl").await {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => String::new(),
    }
}

fn scan_absolute_paths(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut found = std::collections::BTreeSet::new();
    for i in 0..bytes.len().saturating_sub(2) {
        if (bytes[i] == b'"' || bytes[i] == b'\'') && bytes[i + 1] == b'/' {
            let next = bytes[i + 2];
            if next.is_ascii_alphanumeric() || matches!(next, b'.' | b'_' | b'-') {
                let mut j = i + 1;
                while j < bytes.len() && j < i + 1 + 80 {
                    let c = bytes[j];
                    if c == b'"' || c == b'\'' || c == b'\n' || c == b' ' {
                        break;
                    }
                    j += 1;
                }
                found.insert(String::from_utf8_lossy(&bytes[i + 1..j]).into_owned());
            }
        }
    }
    found.into_iter().take(20).collect()
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-8").await {
        delete_space(&spaces, &old.id).await;
    }
    let outcome = create_space(&spaces, "pasokon-b0-8", HashMap::new()).await?;
    let id = outcome.info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let spacesd = space.spacesd()?;
        let raw = spacesd.inner().clone();
        let (host, port) = endpoint_host_port(&spacesd.endpoint());
        let space_addr = format!("{host}:{port}");
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;

        let f1 = space.bash("cua-fixtures start form".into(), Some(60_000)).await?;
        let f2 = space.bash("cua-fixtures start http".into(), Some(60_000)).await?;
        println!(
            "fact8: fixtures form exit={:?} http exit={:?}",
            f1.exit_code, f2.exit_code
        );
        tokio::time::sleep(Duration::from_millis(600)).await;
        // Focus the form Name entry so viewer media input has a target.
        let list = raw.windows().list_windows(pb::ListWindowsRequest::default()).await?.into_inner();
        if let Some(w) = list.windows.iter().find(|w| w.title.contains("CUA Fixture Form")) {
                let _ = raw
                    .windows()
                    .activate_window(pb::ActivateWindowRequest { window: w.r#ref.clone() })
                    .await;
                let b = w.bounds.unwrap_or_default();
                let _ = raw
                    .computer()
                    .pointer(pb::PointerRequest {
                        target: None,
                        action: Some(pb::pointer_request::Action::Click(pb::PointerClick {
                            position: Some(pb::Point {
                                x: b.x + 150.0,
                                y: b.y + 28.0,
                            }),
                            button: pb::MouseButton::Left as i32,
                            count: 1,
                            modifiers: vec![],
                        })),
                    })
                    .await;
                tokio::time::sleep(Duration::from_millis(250)).await;
        }

        let view = raw
            .system()
            .create_viewer_ticket(pb::CreateViewerTicketRequest {
                policy: pb::SessionPolicy::ViewOnly as i32,
                ..Default::default()
            })
            .await?
            .into_inner();
        let input = raw
            .system()
            .create_viewer_ticket(pb::CreateViewerTicketRequest {
                policy: pb::SessionPolicy::AllowActivation as i32,
                ..Default::default()
            })
            .await?
            .into_inner();
        println!(
            "fact8: CreateViewerTicket view_only path_prefix_ok={} ticket_len={} files={} expires_at={}",
            view.viewer_path.starts_with("/viewer/#ticket="),
            view.ticket.len(),
            !view.files_root.is_empty(),
            view.expires_at.is_some()
        );
        println!(
            "fact8: CreateViewerTicket input path_prefix_ok={} ticket_len={} expires_at={}",
            input.viewer_path.starts_with("/viewer/#ticket="),
            input.ticket.len(),
            input.expires_at.is_some()
        );

        let nonce = format!(
            "b0{:x}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let proxy = ProxyServer::start(space_addr.clone(), nonce.clone()).await?;
        println!("fact8: axum proxy on http://{}/x/{nonce}/", proxy.addr);

        // Page and assets through the prefix.
        let root_path = format!("/x/{nonce}/");
        let root = http_request(&proxy.addr, "GET", &root_path, &[], &[]).await?;
        println!(
            "fact8: GET {root_path} -> status={} location={:?}",
            root.status,
            root.header("location")
        );
        let page_path = format!("/x/{nonce}/viewer/");
        let page = http_request(&proxy.addr, "GET", &page_path, &[], &[]).await?;
        let page_text = String::from_utf8_lossy(&page.body).into_owned();
        println!(
            "fact8: GET {page_path} -> status={} type={:?} bytes={} has_relative_script={}",
            page.status,
            page.header("content-type"),
            page.body.len(),
            page_text.contains("./viewer.js")
        );
        let js_path = format!("/x/{nonce}/viewer/viewer.js");
        let js = http_request(&proxy.addr, "GET", &js_path, &[], &[]).await?;
        let js_text = String::from_utf8_lossy(&js.body).into_owned();
        let css_path = format!("/x/{nonce}/viewer/index.css");
        let css = http_request(&proxy.addr, "GET", &css_path, &[], &[]).await?;
        println!(
            "fact8: assets viewer.js status={} bytes={} css status={} bytes={}",
            js.status,
            js.body.len(),
            css.status,
            css.body.len()
        );
        let mut abs = scan_absolute_paths(&page_text);
        abs.extend(scan_absolute_paths(&js_text));
        abs.sort();
        abs.dedup();
        println!("fact8: absolute path literals in page/js={abs:?}");

        // gRPC-Web calls through the prefix with the view-only ticket.
        let caps_path = format!("/x/{nonce}/cua.env.v1.SystemService/GetCapabilities");
        let caps = grpc_web_call(
            &proxy.addr,
            &caps_path,
            Some(&view.ticket),
            &pb::GetCapabilitiesRequest {}.encode_to_vec(),
        )
        .await?;
        let caps_msg = caps
            .message
            .as_deref()
            .and_then(|m| pb::GetCapabilitiesResponse::decode(m).ok());
        println!(
            "fact8: grpc-web through prefix GetCapabilities http={} grpc={:?} version={:?} os={:?}",
            caps.http_status,
            caps.grpc_status,
            caps_msg.as_ref().map(|c| c.version.clone()),
            caps_msg.as_ref().and_then(|c| c.os.as_ref().map(|o| o.name.clone()))
        );
        let displays_path = format!("/x/{nonce}/cua.env.v1.ComputerService/ListDisplays");
        let displays = grpc_web_call(
            &proxy.addr,
            &displays_path,
            Some(&view.ticket),
            &pb::ListDisplaysRequest {}.encode_to_vec(),
        )
        .await?;
        let displays_msg = displays
            .message
            .as_deref()
            .and_then(|m| pb::ListDisplaysResponse::decode(m).ok());
        println!(
            "fact8: grpc-web through prefix ListDisplays http={} grpc={:?} displays={:?}",
            displays.http_status,
            displays.grpc_status,
            displays_msg.as_ref().map(|d| d.displays.len())
        );

        // /media through the prefix with the view-only ticket.
        let media = grpc_open_media(&proxy.addr, &format!("/x/{nonce}"), &view.ticket, pb::SessionPolicy::AllowActivation as i32).await?;
        println!(
            "fact8: grpc-web OpenMedia through prefix ok wire={} policy={} (requested AllowActivation=3) ws_path_has_media={}",
            media.wire_version,
            media.policy,
            media.ws_path.starts_with("/media?ticket=")
        );
        let media_url_path = format!("/x/{nonce}{}", media.ws_path);
        let mut ws = ws_connect(&proxy.addr, &media_url_path).await?;
        let opened = ws_read_until_opened(&mut ws).await;
        match &opened {
            Ok(p) => println!(
                "fact8: /media via prefix session_opened ok session_matches={} policy={}",
                p.get("session_id").and_then(Value::as_str) == Some(media.media_session_id.as_str()),
                p.get("policy").map(|v| v.to_string()).unwrap_or_default()
            ),
            Err(e) => println!("fact8: /media via prefix session_opened ERR {}", trim(e, 200)),
        }
        let first = wait_video_or_state(&mut ws).await;
        println!("fact8: /media via prefix first message={first:?}");
        // View-only input over media: send a text commit on the view-only session.
        let view_seq = 5000u64;
        let view_send = send_input(&mut ws, &media.media_session_id, view_seq, "viewonly-must-not-land").await;
        let view_ack = wait_input_result(&mut ws, view_seq).await;
        println!(
            "fact8: view-only ticket media input send_ok={} result={:?}",
            view_send.is_ok(),
            view_ack.as_ref().map_err(|e| trim(e, 200))
        );
        drop(ws);
        let _ = raw
            .stream()
            .close_media(pb::CloseMediaRequest {
                media_session_id: media.media_session_id.clone(),
            })
            .await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        let log = form_log(&raw).await;
        println!(
            "fact8: view-only media input reached window={}",
            log.contains("viewonly-must-not-land")
        );

        // Direct input RPC with the view-only ticket.
        let viewer_client =
            cua_spacesd_client::SpacesdClient::connect_url(&space_addr, Some(view.ticket.clone()))
                .await
                .map_err(|e| format!("viewer client connect: {e}"))?;
        let ptr = viewer_client
            .pointer(
                None,
                pb::pointer_request::Action::Click(pb::PointerClick {
                    position: Some(pb::Point { x: 500.0, y: 300.0 }),
                    button: pb::MouseButton::Left as i32,
                    count: 1,
                    modifiers: vec![],
                }),
            )
            .await;
        println!(
            "fact8: view-only ticket direct ComputerService.Pointer refused={} err={}",
            ptr.is_err(),
            trim(&ptr.err().map(|e| e.to_string()).unwrap_or_default(), 200)
        );

        // Input ticket through the proxy.
        let in_media = grpc_open_media(&proxy.addr, &format!("/x/{nonce}"), &input.ticket, pb::SessionPolicy::AllowActivation as i32).await?;
        println!(
            "fact8: input-ticket OpenMedia through prefix policy={} ws_ok={}",
            in_media.policy,
            in_media.ws_path.starts_with("/media?ticket=")
        );
        let in_media_path = format!("/x/{nonce}{}", in_media.ws_path);
        let mut in_ws = ws_connect(&proxy.addr, &in_media_path).await?;
        let in_opened = ws_read_until_opened(&mut in_ws).await;
        println!(
            "fact8: input-ticket /media via prefix opened={}",
            in_opened.is_ok()
        );
        let seq_before = 6000u64;
        let send_before = send_input(&mut in_ws, &in_media.media_session_id, seq_before, "b0-before-cut").await;
        let ack_before = wait_input_result(&mut in_ws, seq_before).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let log_before = form_log(&raw).await;
        println!(
            "fact8: input through open proxy send_ok={} ack={:?} reached_window={}",
            send_before.is_ok(),
            ack_before.as_ref().map_err(|e| trim(e, 160)),
            log_before.contains("b0-before-cut")
        );

        // Cut the proxy's connections, then try to send more input.
        proxy.cut();
        tokio::time::sleep(Duration::from_millis(300)).await;
        proxy.abort();
        let seq_after = 6001u64;
        let send_after = send_input(&mut in_ws, &in_media.media_session_id, seq_after, "b0-after-cut").await;
        let ack_after = wait_input_result(&mut in_ws, seq_after).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let log_after = form_log(&raw).await;
        println!(
            "fact8: after proxy cut send_ok={} ack={:?} reached_window={} input_stopped_at_once={}",
            send_after.is_ok(),
            ack_after.as_ref().map_err(|e| trim(e, 160)),
            log_after.contains("b0-after-cut"),
            !log_after.contains("b0-after-cut")
        );
        drop(in_ws);
        let _ = raw
            .stream()
            .close_media(pb::CloseMediaRequest {
                media_session_id: in_media.media_session_id.clone(),
            })
            .await;

        // Same input ticket used directly against the Space's own port afterwards.
        let direct = grpc_open_media(&space_addr, "", &input.ticket, pb::SessionPolicy::AllowActivation as i32).await;
        match direct {
            Ok(d) => {
                println!(
                    "fact8: after cut same ticket direct to Space port OpenMedia ok policy={} ws_ok={}",
                    d.policy,
                    d.ws_path.starts_with("/media?ticket=")
                );
                match ws_connect(&space_addr, &d.ws_path).await {
                    Ok(mut dws) => {
                        let opened = ws_read_until_opened(&mut dws).await;
                        println!("fact8: direct media socket opened={}", opened.is_ok());
                        let seq_direct = 7000u64;
                        let send_direct = send_input(&mut dws, &d.media_session_id, seq_direct, "b0-direct-after-cut").await;
                        let ack_direct = wait_input_result(&mut dws, seq_direct).await;
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        let log_direct = form_log(&raw).await;
                        println!(
                            "fact8: direct after cut send_ok={} ack={:?} reached_window={}",
                            send_direct.is_ok(),
                            ack_direct.as_ref().map_err(|e| trim(e, 160)),
                            log_direct.contains("b0-direct-after-cut")
                        );
                        drop(dws);
                    }
                    Err(e) => println!("fact8: direct media socket ERR {}", trim(&e, 200)),
                }
                let _ = raw
                    .stream()
                    .close_media(pb::CloseMediaRequest {
                        media_session_id: d.media_session_id.clone(),
                    })
                    .await;
            }
            Err(e) => println!("fact8: direct OpenMedia after cut ERR {}", trim(&e, 200)),
        }
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}
