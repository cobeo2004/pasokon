use std::time::{Duration, Instant};

use cua_spacesd_client::Command;
use pasokon::backend::SpaceBackend;
use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::setup;
use crate::tools::{op, start_daemon, wait_space};
use crate::viewer_support::{
    clear_entry, form_log, form_window, key, measure, open_stream, send, wait_entry,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_viewer_streams_video_and_person_input() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let limits = Limits { memory_mb: 1024, ..Limits::default() };
        let (deploy, _hub, _server) =
            start_daemon(&env.backend, &temp.path().join("state.json"), limits).await;
        let created = op(deploy.port, &deploy.operator, "POST", "/v1/operator/spaces", json!({"name": "Live Viewer", "workspace": null})).await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let id = SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("id");
        wait_space(&deploy, id, "running").await;
        let raw = env.backend.connect(id).await.expect("connect");
        let started = raw.run(Command::new("cua-fixtures").arg("start").arg("form").timeout(Duration::from_secs(20))).await.expect("fixture");
        assert!(started.success(), "fixture failed: {} {}", started.stdout_str(), started.stderr_str());
        let _ = form_window(&raw).await;
        let mover = tokio::spawn({
            let raw = raw.clone();
            async move {
                let _ = raw.run(Command::new("bash").arg("-lc").arg(
                    "for i in $(seq 1 500); do xdotool search --name 'CUA Fixture Form' windowmove $((150 + (i*13)%500)) $((120 + (i*7)%300)) 2>/dev/null; sleep 0.03; done"
                ).timeout(Duration::from_secs(30))).await;
            }
        });
        let (mut panel, _) = open_stream(deploy.port, &deploy.operator, id, "panel").await;
        let (panel_frames, pw, ph) = measure(&mut panel, 5, 960).await;
        let panel_fps = panel_frames as f64 / 5.0;
        drop(panel);
        let (mut tab, _) = open_stream(deploy.port, &deploy.operator, id, "tab").await;
        let (tab_frames, tw, th) = measure(&mut tab, 5, 1600).await;
        let tab_fps = tab_frames as f64 / 5.0;
        drop(tab);
        println!("live viewer: panel {pw}x{ph} {panel_fps:.2} fps; tab {tw}x{th} {tab_fps:.2} fps");
        assert!(panel_fps >= 2.0, "panel fps too low: {panel_fps}");
        assert!(tab_fps >= 2.0, "tab fps too low: {tab_fps}");
        mover.abort();

        let displays = raw.displays().await.expect("displays");
        let bounds = displays.iter().find(|d| d.primary).and_then(|d| d.bounds).expect("primary bounds");
        let (width, height) = (bounds.width, bounds.height);
        let take = op(deploy.port, &deploy.operator, "POST", &format!("/v1/operator/spaces/{id}/take"), json!({})).await;
        assert_eq!(take.status, 200, "take: {}", take.text());
        let epoch = take.json()["lease"]["epoch"].as_u64().expect("epoch");
        let (input_stream, viewer_id) = open_stream(deploy.port, &deploy.operator, id, "idle").await;
        let (_window, fx, fy) = form_window(&raw).await;
        let point = |px: f64, py: f64| json!({"x": px / width, "y": py / height});
        let cx = fx + 210.0;
        let cy = fy + 30.0;
        send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
            {"kind":"move","x":cx/width,"y":cy/height,"mods":[]},
            {"kind":"button","button":"left","down":true,"x":cx/width,"y":cy/height,"mods":[]},
            {"kind":"button","button":"left","down":false,"x":cx/width,"y":cy/height,"mods":[]},
        ])).await;
        let mut text_events = Vec::new();
        for ch in "hello live".chars() {
            let code = if ch == ' ' { "Space".to_string() } else { format!("Key{}", ch.to_ascii_uppercase()) };
            let key = ch.to_string();
            text_events.push(json!({"kind":"key","key":key,"code":code,"down":true,"repeat":false,"mods":[]}));
            text_events.push(json!({"kind":"key","key":key,"code":code,"down":false,"repeat":false,"mods":[]}));
        }
        send(deploy.port, &deploy.operator, &viewer_id, epoch, Value::Array(text_events)).await;
        wait_entry(&raw, "hello live").await;

        clear_entry(deploy.port, &deploy.operator, &viewer_id, epoch).await;
        wait_entry(&raw, "").await;
        send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
            key("a", "KeyA", true, false)
        ])).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
            key("a", "KeyA", false, false)
        ])).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let repeat_text = form_log(&raw).await.iter().rev().find(|e| e["type"] == "entry_changed").and_then(|e| e["text"].as_str()).unwrap_or("").to_string();
        println!("live viewer repeat check: {repeat_text:?}");

        clear_entry(deploy.port, &deploy.operator, &viewer_id, epoch).await;
        wait_entry(&raw, "").await;
        send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
            key("Shift", "ShiftLeft", true, false),
            key("A", "KeyA", true, false),
            key("A", "KeyA", false, false),
            key("B", "KeyB", true, false),
            key("B", "KeyB", false, false),
            key("ArrowLeft", "ArrowLeft", true, false),
            key("ArrowLeft", "ArrowLeft", false, false),
            key("Shift", "ShiftLeft", false, false),
        ])).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let shift_text = form_log(&raw).await.iter().rev().find(|e| e["type"] == "entry_changed").and_then(|e| e["text"].as_str()).unwrap_or("").to_string();
        send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
            key("Backspace", "Backspace", true, false),
            key("Backspace", "Backspace", false, false),
        ])).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let shift_after = form_log(&raw).await.iter().rev().find(|e| e["type"] == "entry_changed").and_then(|e| e["text"].as_str()).unwrap_or("").to_string();
        println!("live viewer shift check: after typing {shift_text:?}, after backspace {shift_after:?}");
        assert_eq!(shift_text, "AB");
        assert_eq!(shift_after, "A");

        let (_win, before_x, before_y) = form_window(&raw).await;
        let (sx, sy) = (fx + 210.0, fy - 12.0);
        send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
            {"kind":"button","button":"left","down":true,"x":sx/width,"y":sy/height,"mods":[]}
        ])).await;
        for step in 1..=8 {
            let t = step as f64 / 8.0;
            let (px, py) = (sx + 80.0 * t, sy + 80.0 * t);
            send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
                {"kind":"move","x":px/width,"y":py/height,"mods":[]}
            ])).await;
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        let (ex, ey) = (sx + 80.0, sy + 80.0);
        send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
            {"kind":"button","button":"left","down":false,"x":ex/width,"y":ey/height,"mods":[]}
        ])).await;
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let (_, x, y) = form_window(&raw).await;
            if (x, y) != (before_x, before_y) {
                assert!((x - before_x).abs() > 5.0 || (y - before_y).abs() > 5.0);
                break;
            }
            assert!(Instant::now() < deadline, "drag did not move the window");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        send(deploy.port, &deploy.operator, &viewer_id, epoch, json!([
            {"kind":"scroll","x":cx/width,"y":cy/height,"dx":0.0,"dy":120.0,"mods":[]}
        ])).await;
        drop(input_stream);
        let _ = point;
    }).await;
}
