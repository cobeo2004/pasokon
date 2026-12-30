use std::collections::HashMap;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::common::*;
use crate::facts::maybe_delete;

fn strict_mods(v: &Value) -> Result<Vec<String>, String> {
    let arr = v
        .get("mods")
        .and_then(Value::as_array)
        .ok_or("motion event has no mods array")?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        out.push(
            item.as_str()
                .ok_or("motion event mod is not a string")?
                .to_string(),
        );
    }
    Ok(out)
}

async fn read_motion_events(
    client: &cua_spacesd_client::SpacesdClient,
) -> Result<Vec<Value>, String> {
    let bytes = client
        .download("/tmp/cua-fixtures/grid.jsonl")
        .await
        .map_err(|e| format!("read grid.jsonl: {e}"))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut events = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let value: Value =
            serde_json::from_str(line).map_err(|e| format!("grid.jsonl line: {e}"))?;
        if value.get("type").and_then(Value::as_str) == Some("motion") {
            events.push(value);
        }
    }
    Ok(events)
}

async fn move_pointer(
    client: &cua_spacesd_client::SpacesdClient,
    x: f64,
    y: f64,
) -> Result<(), String> {
    client
        .computer()
        .pointer(pb::PointerRequest {
            target: None,
            action: Some(pb::pointer_request::Action::Move(pb::PointerMove {
                position: Some(pb::Point { x, y }),
                duration: None,
            })),
        })
        .await
        .map_err(|e| format!("pointer move: {e}"))?;
    Ok(())
}

async fn move_and_wait_motion(
    client: &cua_spacesd_client::SpacesdClient,
    x: f64,
    y: f64,
    label: &str,
) -> Result<(usize, Vec<String>), String> {
    let before = read_motion_events(client).await?.len();
    move_pointer(client, x, y).await?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let events = read_motion_events(client).await?;
        if events.len() > before {
            let count = events.len();
            let mods = strict_mods(&events[count - 1])?;
            println!(
                "fact7: {label} pointer=({x:.1},{y:.1}) motion_events_before={before} motion_events_after={count} mods={mods:?}"
            );
            return Ok((count, mods));
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "{label}: no new motion event within 3s (motion_events={before})"
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn connect_client(
    addr: &str,
    token: &str,
) -> Result<cua_spacesd_client::SpacesdClient, String> {
    cua_spacesd_client::SpacesdClient::connect_url(addr, Some(token.to_string()))
        .await
        .map_err(|e| format!("client connect: {e}"))
}

fn shift_key() -> pb::KeyInput {
    pb::KeyInput {
        key: Some(pb::key_input::Key::Named(pb::Key::ShiftLeft as i32)),
    }
}

async fn key_action(
    client: &cua_spacesd_client::SpacesdClient,
    action: pb::keyboard_request::Action,
) -> Result<(), String> {
    client
        .computer()
        .keyboard(pb::KeyboardRequest {
            target: None,
            action: Some(action),
        })
        .await
        .map_err(|e| format!("keyboard action: {e}"))?;
    Ok(())
}

async fn pointer_action(
    client: &cua_spacesd_client::SpacesdClient,
    action: pb::pointer_request::Action,
) -> Result<(), String> {
    client
        .computer()
        .pointer(pb::PointerRequest {
            target: None,
            action: Some(action),
        })
        .await
        .map_err(|e| format!("pointer action: {e}"))?;
    Ok(())
}

async fn wait_until(target: Instant) {
    let now = Instant::now();
    if target > now {
        tokio::time::sleep(target - now).await;
    }
}

fn has_mod(mods: &[String], name: &str) -> bool {
    mods.iter().any(|m| m == name)
}

async fn open_media_ws(
    raw: &cua_spacesd_client::SpacesdClient,
    host_port: &str,
) -> Result<(pb::OpenMediaResponse, WsStream), String> {
    let resp = raw
        .stream()
        .open_media(pb::OpenMediaRequest {
            target: Some(pb::MediaTarget {
                target: Some(pb::media_target::Target::DisplayId("primary".into())),
            }),
            codecs: vec![pb::MediaCodec::H264 as i32],
            max_fps: 12,
            max_dimension: 960,
            policy: pb::SessionPolicy::AllowActivation as i32,
            ..Default::default()
        })
        .await
        .map_err(|e| format!("OpenMedia: {e}"))?
        .into_inner();
    let mut ws = ws_connect(host_port, &resp.ws_path).await?;
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    let value: Value =
                        serde_json::from_str(text.as_str()).map_err(|e| e.to_string())?;
                    match value.get("type").and_then(Value::as_str) {
                        Some("session_opened") => return Ok::<(), String>(()),
                        Some("error") => return Err(value.to_string()),
                        _ => {}
                    }
                }
                Some(Ok(Message::Binary(_))) | Some(Ok(_)) => {}
                Some(Err(e)) => return Err(e.to_string()),
                None => return Err("media socket closed before session_opened".into()),
            }
        }
    })
    .await
    .map_err(|_| "timeout waiting for session_opened".to_string())??;
    Ok((resp, ws))
}

async fn media_send_batch(
    ws: &mut WsStream,
    session_id: &str,
    first_sequence: u64,
    events: Vec<Value>,
) -> Result<(), String> {
    let through = first_sequence + events.len() as u64 - 1;
    let msg = json!({
        "type": "interactive_input",
        "payload": {
            "session_id": session_id,
            "first_sequence": first_sequence,
            "events": events
        }
    });
    ws_send_json(ws, &msg).await?;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    let value: Value =
                        serde_json::from_str(text.as_str()).map_err(|e| e.to_string())?;
                    let typ = value.get("type").and_then(Value::as_str).unwrap_or("");
                    if typ == "interactive_input_acknowledgement" {
                        let payload = value.get("payload").cloned().unwrap_or(Value::Null);
                        if payload.get("through_sequence").and_then(Value::as_u64) == Some(through)
                        {
                            let delivered = payload
                                .get("delivered")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            if !delivered {
                                return Err(format!(
                                    "media input not delivered: {}",
                                    payload
                                        .get("error")
                                        .map(Value::to_string)
                                        .unwrap_or_else(|| "no error detail".into())
                                ));
                            }
                            return Ok::<(), String>(());
                        }
                    }
                    if typ == "error" {
                        return Err(value.to_string());
                    }
                }
                Some(Ok(Message::Binary(_))) | Some(Ok(_)) => {}
                Some(Err(e)) => return Err(e.to_string()),
                None => return Err("media socket closed before input ack".into()),
            }
        }
    })
    .await
    .map_err(|_| "timeout waiting for media input ack".to_string())??;
    Ok(())
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-7").await {
        delete_space(&spaces, &old.id).await;
    }
    let info = create_space(&spaces, "pasokon-b0-7", HashMap::new()).await?;
    let id = info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let spacesd = space.spacesd()?;
        let raw = spacesd.inner().clone();
        let (host, port) = endpoint_host_port(&spacesd.endpoint());
        let addr = format!("{host}:{port}");
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;

        let tools = space
            .bash(
                "which xdotool 2>/dev/null || echo NO_XDOTOOL; which xinput 2>/dev/null || echo NO_XINPUT; which xev 2>/dev/null || echo NO_XEV".into(),
                Some(15_000),
            )
            .await?;
        if tools.exit_code != Some(0) {
            return Err(format!("tools check failed: {}", tools.stderr.trim()).into());
        }
        println!("fact7: image tools: {}", tools.stdout.trim().replace('\n', ", "));

        let start = space
            .bash("cua-fixtures start grid".into(), Some(60_000))
            .await?;
        if start.exit_code != Some(0) {
            return Err(format!("grid fixture start failed: {}", start.stderr.trim()).into());
        }
        println!("fact7: grid fixture out={}", start.stdout.trim());
        let mut grid = None;
        for _ in 0..40 {
            let list = raw
                .windows()
                .list_windows(pb::ListWindowsRequest::default())
                .await?
                .into_inner();
            grid = list
                .windows
                .into_iter()
                .find(|w| w.title.contains("CUA Fixture Grid"));
            if grid.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let grid = grid.ok_or("grid window missing")?;
        let bounds = grid.bounds.ok_or("grid window has no bounds")?;
        let grid_ref = grid
            .r#ref
            .clone()
            .ok_or("grid window has no WindowRef")?;
        let cx = bounds.x + bounds.width / 2.0;
        let cy = bounds.y + bounds.height / 2.0;
        raw.windows()
            .activate_window(pb::ActivateWindowRequest {
                window: Some(grid_ref),
            })
            .await?;
        println!(
            "fact7: grid window pid={:?} bounds=({:.0},{:.0},{:.0},{:.0}) pointer=({cx:.0},{cy:.0})",
            grid.app.as_ref().map(|a| a.pid),
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height
        );

        let token = spacesd.inner().token().ok_or("no spacesd token")?.to_string();

        // Part 1: one client sends Shift down and left button down, then is
        // dropped without releases.
        let down_client = connect_client(&addr, &token).await?;
        key_action(
            &down_client,
            pb::keyboard_request::Action::Down(pb::KeyboardDown {
                key: Some(shift_key()),
            }),
        )
        .await?;
        pointer_action(
            &down_client,
            pb::pointer_request::Action::Down(pb::PointerDown {
                position: Some(pb::Point { x: cx, y: cy }),
                button: pb::MouseButton::Left as i32,
            }),
        )
        .await?;
        let down_at = Instant::now();
        println!("fact7: sent Shift down and left button down on one connection");
        drop(down_client);
        println!("fact7: dropped that connection without sending releases");

        let read_client = connect_client(&addr, &token).await?;

        wait_until(down_at + Duration::from_secs(1)).await;
        let (_, mods_1s) = move_and_wait_motion(&read_client, cx + 6.0, cy + 3.0, "after 1s").await?;

        wait_until(down_at + Duration::from_secs(10)).await;
        let (_, mods_10s) =
            move_and_wait_motion(&read_client, cx - 6.0, cy - 3.0, "after 10s").await?;

        // Up actions come from a new client opened after the first was dropped.
        let up_client = connect_client(&addr, &token).await?;
        key_action(
            &up_client,
            pb::keyboard_request::Action::Up(pb::KeyboardUp {
                key: Some(shift_key()),
            }),
        )
        .await?;
        pointer_action(
            &up_client,
            pb::pointer_request::Action::Up(pb::PointerUp {
                position: Some(pb::Point {
                    x: cx - 6.0,
                    y: cy - 3.0,
                }),
                button: pb::MouseButton::Left as i32,
            }),
        )
        .await?;
        println!("fact7: new connection sent Shift up and left button up");
        // Reading uses read_client, a different client from the up sender.
        let (_, mods_after_up) =
            move_and_wait_motion(&read_client, cx, cy, "after up actions").await?;
        if has_mod(&mods_after_up, "shift") || has_mod(&mods_after_up, "button1") {
            return Err(format!(
                "Shift or left button still down after up actions: {mods_after_up:?}"
            )
            .into());
        }
        println!(
            "fact7: SUMMARY shift_down_1s={} button_down_1s={} shift_down_10s={} button_down_10s={} released_after_new_connection_up=true",
            has_mod(&mods_1s, "shift"),
            has_mod(&mods_1s, "button1"),
            has_mod(&mods_10s, "shift"),
            has_mod(&mods_10s, "button1")
        );

        // Part 2: press Shift and left button through a media socket, close
        // it without releasing, observe, then release through ComputerService
        // from a new client.
        let displays = raw
            .computer()
            .list_displays(pb::ListDisplaysRequest {})
            .await?
            .into_inner();
        let primary = displays
            .displays
            .iter()
            .find(|d| d.primary)
            .or_else(|| displays.displays.first())
            .ok_or("no display for media input")?;
        let size = primary
            .native_size
            .ok_or("primary display has no native_size")?;
        let nx = cx / f64::from(size.width);
        let ny = cy / f64::from(size.height);
        let (media, mut media_ws) = open_media_ws(&raw, &addr).await?;
        let media_sid = media.media_session_id.clone();
        media_send_batch(
            &mut media_ws,
            &media_sid,
            100,
            vec![
                json!({"kind": "key", "key": "Shift", "state": "down", "modifiers": [], "repeat": false}),
                json!({
                    "kind": "pointer",
                    "phase": "down",
                    "button": "left",
                    "x_normalized": nx,
                    "y_normalized": ny,
                    "modifiers": []
                }),
            ],
        )
        .await?;
        let (_, media_mods_down) =
            move_and_wait_motion(&read_client, cx + 2.0, cy + 2.0, "after media down").await?;
        if !has_mod(&media_mods_down, "shift") || !has_mod(&media_mods_down, "button1") {
            return Err(format!(
                "media downs not confirmed by motion mods: {media_mods_down:?}"
            )
            .into());
        }
        println!("fact7: media socket downs confirmed mods={media_mods_down:?}");

        media_ws
            .close(None)
            .await
            .map_err(|e| format!("media socket close: {e}"))?;
        drop(media_ws);
        println!("fact7: closed media socket without sending releases");
        tokio::time::sleep(Duration::from_millis(800)).await;
        let (_, media_mods_closed) =
            move_and_wait_motion(&read_client, cx - 2.0, cy - 2.0, "after media close").await?;
        let shift_still_down = has_mod(&media_mods_closed, "shift");
        let button_still_down = has_mod(&media_mods_closed, "button1");
        println!(
            "fact7: after media socket close shift_still_down={shift_still_down} button_still_down={button_still_down} mods={media_mods_closed:?}"
        );

        let release_client = connect_client(&addr, &token).await?;
        key_action(
            &release_client,
            pb::keyboard_request::Action::Up(pb::KeyboardUp {
                key: Some(shift_key()),
            }),
        )
        .await?;
        pointer_action(
            &release_client,
            pb::pointer_request::Action::Up(pb::PointerUp {
                position: Some(pb::Point {
                    x: cx - 2.0,
                    y: cy - 2.0,
                }),
                button: pb::MouseButton::Left as i32,
            }),
        )
        .await?;
        let (_, media_mods_released) =
            move_and_wait_motion(&read_client, cx, cy, "after media release").await?;
        let media_released =
            !has_mod(&media_mods_released, "shift") && !has_mod(&media_mods_released, "button1");
        println!(
            "fact7: after ComputerService release via new client mods={media_mods_released:?} released={media_released}"
        );
        raw.stream()
            .close_media(pb::CloseMediaRequest {
                media_session_id: media_sid,
            })
            .await?;
        if !media_released {
            return Err(format!(
                "Shift or left button still down after media release: {media_mods_released:?}"
            )
            .into());
        }
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}
