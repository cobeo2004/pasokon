use std::collections::HashMap;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use serde_json::Value;

use crate::common::*;
use crate::facts::maybe_delete;

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-7").await {
        delete_space(&spaces, &old.id).await;
    }
    let outcome = create_space(&spaces, "pasokon-b0-7", HashMap::new()).await?;
    let id = outcome.info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let spacesd = space.spacesd()?;
        let raw = spacesd.inner().clone();
        let (host, port) = endpoint_host_port(&spacesd.endpoint());
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;

        let tools = space
            .bash(
                "which xdotool 2>/dev/null || echo NO_XDOTOOL; which xinput 2>/dev/null || echo NO_XINPUT; which xev 2>/dev/null || echo NO_XEV".into(),
                Some(15_000),
            )
            .await?;
        println!("fact7: image tools: {}", tools.stdout.trim().replace('\n', ", "));

        let start = space
            .bash("cua-fixtures start grid".into(), Some(60_000))
            .await?;
        println!("fact7: grid fixture exit={:?} out={}", start.exit_code, start.stdout.trim());
        let mut grid = None;
        for _ in 0..40 {
            let list = raw.windows().list_windows(pb::ListWindowsRequest::default()).await?.into_inner();
            grid = list.windows.into_iter().find(|w| w.title.contains("CUA Fixture Grid"));
            if grid.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let grid = grid.ok_or("grid window missing")?;
        let bounds = grid.bounds.unwrap_or_default();
        let cx = bounds.x + bounds.width / 2.0;
        let cy = bounds.y + bounds.height / 2.0;
        raw.windows()
            .activate_window(pb::ActivateWindowRequest { window: grid.r#ref.clone() })
            .await?;
        let move_to = |x: f64, y: f64| {
            let raw = raw.clone();
            async move {
                raw.computer()
                    .pointer(pb::PointerRequest {
                        target: None,
                        action: Some(pb::pointer_request::Action::Move(pb::PointerMove {
                            position: Some(pb::Point { x, y }),
                            duration: None,
                        })),
                    })
                    .await
            }
        };
        let _ = move_to(cx, cy).await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        println!(
            "fact7: grid window pid={:?} bounds=({:.0},{:.0},{:.0},{:.0}) pointer=({cx:.0},{cy:.0})",
            grid.app.as_ref().map(|a| a.pid),
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height
        );

        // A second client connection sends the downs and is then dropped without ups.
        let token = spacesd.inner().token().ok_or("no spacesd token")?.to_string();
        let addr = format!("{host}:{port}");
        let drop_client = cua_spacesd_client::SpacesdClient::connect_url(&addr, Some(token.clone()))
            .await
            .map_err(|e| format!("drop client connect: {e}"))?;
        let shift = pb::KeyInput {
            key: Some(pb::key_input::Key::Named(pb::Key::ShiftLeft as i32)),
        };
        let down_key = drop_client
            .computer()
            .keyboard(pb::KeyboardRequest {
                target: None,
                action: Some(pb::keyboard_request::Action::Down(pb::KeyboardDown {
                    key: Some(shift.clone()),
                })),
            })
            .await;
        let down_btn = drop_client
            .computer()
            .pointer(pb::PointerRequest {
                target: None,
                action: Some(pb::pointer_request::Action::Down(pb::PointerDown {
                    position: Some(pb::Point { x: cx, y: cy }),
                    button: pb::MouseButton::Left as i32,
                })),
            })
            .await;
        let down_at = Instant::now();
        println!(
            "fact7: sent Shift down ok={} and left button down ok={} on one connection",
            down_key.is_ok(),
            down_btn.is_ok()
        );
        drop(drop_client);
        println!("fact7: dropped that connection without sending releases");

        async fn read_mods(space: &cua_spacesd_client::SpacesdClient) -> Result<Vec<String>, String> {
            let bytes = space.download("/tmp/cua-fixtures/grid.jsonl").await.map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&bytes);
            let mut last: Option<Value> = None;
            for line in text.lines() {
                if let Ok(v) = serde_json::from_str::<Value>(line)
                    && v.get("type").and_then(Value::as_str) == Some("motion")
                {
                    last = Some(v);
                }
            }
            let v = last.ok_or("no motion event logged")?;
            let mods: Vec<String> = v
                .get("mods")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            Ok(mods)
        }

        let wait_until = |target: Instant| async move {
            let now = Instant::now();
            if target > now {
                tokio::time::sleep(target - now).await;
            }
        };

        wait_until(down_at + Duration::from_secs(1)).await;
        let _ = move_to(cx + 6.0, cy + 3.0).await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        let mods_1s = read_mods(&raw).await.unwrap_or_default();
        println!("fact7: after 1s (new connection moved pointer): mods={mods_1s:?}");

        wait_until(down_at + Duration::from_secs(10)).await;
        let _ = move_to(cx - 6.0, cy - 3.0).await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        let mods_10s = read_mods(&raw).await.unwrap_or_default();
        println!("fact7: after 10s (new connection moved pointer): mods={mods_10s:?}");

        // Send the up actions from a new connection.
        let up_key = raw
            .computer()
            .keyboard(pb::KeyboardRequest {
                target: None,
                action: Some(pb::keyboard_request::Action::Up(pb::KeyboardUp {
                    key: Some(shift),
                })),
            })
            .await;
        let up_btn = raw
            .computer()
            .pointer(pb::PointerRequest {
                target: None,
                action: Some(pb::pointer_request::Action::Up(pb::PointerUp {
                    position: Some(pb::Point { x: cx - 6.0, y: cy - 3.0 }),
                    button: pb::MouseButton::Left as i32,
                })),
            })
            .await;
        println!(
            "fact7: new connection sent Shift up ok={} and left button up ok={}",
            up_key.is_ok(),
            up_btn.is_ok()
        );
        let _ = move_to(cx, cy).await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        let mods_after_up = read_mods(&raw).await.unwrap_or_default();
        println!("fact7: after up actions: mods={mods_after_up:?}");
        let has = |mods: &[String], m: &str| mods.iter().any(|x| x == m);
        println!(
            "fact7: SUMMARY shift_down_1s={} button_down_1s={} shift_down_10s={} button_down_10s={} released_after_new_connection_up={}",
            has(&mods_1s, "shift"),
            has(&mods_1s, "button1"),
            has(&mods_10s, "shift"),
            has(&mods_10s, "button1"),
            !has(&mods_after_up, "shift") && !has(&mods_after_up, "button1")
        );
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}
