use std::collections::HashMap;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

use crate::common::*;
use crate::facts::maybe_delete;

enum FrameEvent {
    Video {
        ts: Instant,
        keyframe: bool,
        size: usize,
    },
    Text(String),
}

fn size_stats(mut sizes: Vec<usize>) -> (usize, usize, usize, usize) {
    if sizes.is_empty() {
        return (0, 0, 0, 0);
    }
    sizes.sort_unstable();
    let n = sizes.len();
    let median = if n % 2 == 1 {
        sizes[n / 2]
    } else {
        (sizes[n / 2 - 1] + sizes[n / 2]) / 2
    };
    let p95_idx = ((n as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(n - 1);
    (n, median, sizes[p95_idx], sizes[n - 1])
}

async fn one_video_run(
    raw: &cua_spacesd_client::SpacesdClient,
    host_port: &str,
    max_dimension: u32,
    max_fps: u32,
    bitrate_kbps: u32,
    collect_clip: bool,
) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>> {
    let resp = raw
        .stream()
        .open_media(pb::OpenMediaRequest {
            target: Some(pb::MediaTarget {
                target: Some(pb::media_target::Target::DisplayId("primary".into())),
            }),
            codecs: vec![pb::MediaCodec::H264 as i32],
            max_fps,
            max_dimension,
            bitrate_kbps,
            policy: pb::SessionPolicy::ViewOnly as i32,
            ..Default::default()
        })
        .await?
        .into_inner();
    let sid = resp.media_session_id.clone();
    let mut ws = ws_connect(host_port, &resp.ws_path)
        .await
        .map_err(|e| e.to_string())?;
    let (tx, mut rx) = mpsc::unbounded_channel::<FrameEvent>();
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let reader = tokio::spawn(async move {
        let mut clip: Vec<u8> = Vec::new();
        let mut clip_start: Option<Instant> = None;
        let mut clip_done = false;
        let mut clip_saved = false;
        loop {
            tokio::select! {
                _ = stop_rx.changed() => {
                    if *stop_rx.borrow() { break; }
                }
                msg = ws.next() => {
                    match msg {
                        Some(Ok(tokio_tungstenite::tungstenite::Message::Binary(b))) => {
                            if let Ok(f) = parse_binary_video(&b) {
                                let ts = Instant::now();
                                if collect_clip && !clip_done {
                                    if clip_start.is_none() {
                                        if f.keyframe {
                                            clip_start = Some(ts);
                                            clip.extend_from_slice(&f.payload);
                                        }
                                    } else if clip_start.is_some_and(|s| s.elapsed() < Duration::from_secs(5))
                                        && clip.len() + f.payload.len() <= 1_900_000
                                    {
                                        clip.extend_from_slice(&f.payload);
                                    } else {
                                        clip_done = true;
                                        clip_saved = true;
                                    }
                                }
                                let _ = tx.send(FrameEvent::Video { ts, keyframe: f.keyframe, size: f.size });
                            }
                        }
                        Some(Ok(tokio_tungstenite::tungstenite::Message::Text(t))) => {
                            let _ = tx.send(FrameEvent::Text(t.to_string()));
                        }
                        Some(Ok(_)) => {}
                        Some(Err(_)) | None => break,
                    }
                }
            }
        }
        if !clip_saved && !clip.is_empty() {
            clip_saved = true;
        }
        if clip_saved { Some(clip) } else { None }
    });

    println!(
        "fact6: config {max_dimension}/{max_fps} {bitrate_kbps}kbps negotiated: codec={} wire={} fps={} dim={} bitrate={} policy={} geometry={:?}",
        resp.codec,
        resp.wire_version,
        resp.max_fps,
        resp.max_dimension,
        resp.bitrate_kbps,
        resp.policy,
        resp.geometry
            .as_ref()
            .and_then(|g| g.frame_size.as_ref())
            .map(|s| (s.width, s.height))
    );

    let run_start = Instant::now();
    let deadline = run_start + Duration::from_secs(30);
    let mut key_sizes = Vec::new();
    let mut other_sizes = Vec::new();
    let mut total_bytes = 0usize;
    let mut over_limit = 0usize;
    let mut text_errors = Vec::new();
    let mut requested = false;
    let mut req_at: Option<Instant> = None;
    let mut keyframe_latency: Option<Duration> = None;
    let mut first_frame: Option<Instant> = None;
    let mut last_frame: Option<Instant> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Some(FrameEvent::Video { ts, keyframe, size }) => {
                        if first_frame.is_none() { first_frame = Some(ts); }
                        last_frame = Some(ts);
                        total_bytes += size;
                        if size > 184_320 { over_limit += 1; }
                        if keyframe {
                            if let Some(ra) = req_at
                                && ts >= ra
                            {
                                keyframe_latency = Some(ts.duration_since(ra));
                                req_at = None;
                            }
                            key_sizes.push(size);
                        } else {
                            other_sizes.push(size);
                        }
                    }
                    Some(FrameEvent::Text(t)) => {
                        if t.contains("\"type\":\"error\"") && text_errors.len() < 2 {
                            text_errors.push(t);
                        }
                    }
                    None => break,
                }
            }
            _ = tick.tick() => {
                let now = Instant::now();
                if !requested && now.duration_since(run_start) >= Duration::from_secs(5) {
                    requested = true;
                    req_at = Some(Instant::now());
                    let _ = raw.stream().request_keyframe(pb::RequestKeyframeRequest { media_session_id: sid.clone() }).await;
                }
                if now >= deadline { break; }
            }
        }
    }
    let elapsed = first_frame
        .map(|f| last_frame.unwrap_or(f).duration_since(f).as_secs_f64())
        .unwrap_or(0.0);
    let wall = run_start.elapsed().as_secs_f64();
    let _ = stop_tx.send(true);
    let clip = reader.await.ok().flatten();
    let _ = raw
        .stream()
        .close_media(pb::CloseMediaRequest {
            media_session_id: sid.clone(),
        })
        .await;
    let frames = key_sizes.len() + other_sizes.len();
    let (kn, kmed, kp95, kmax) = size_stats(key_sizes);
    let (on, omed, op95, omax) = size_stats(other_sizes);
    println!(
        "fact6: {max_dimension}/{max_fps} {bitrate_kbps}kbps: frames={frames} keyframes={kn} seconds={wall:.2} fps={:.2} total={} bytes avg_kbps={:.0} over_184320={over_limit}",
        frames as f64 / wall.max(0.001),
        total_bytes,
        total_bytes as f64 * 8.0 / wall.max(0.001) / 1000.0
    );
    println!(
        "fact6: {max_dimension}/{max_fps} {bitrate_kbps}kbps sizes key(n={kn} median={kmed} p95={kp95} max={kmax}) other(n={on} median={omed} p95={op95} max={omax}) frame_span={elapsed:.2}s",
    );
    println!(
        "fact6: {max_dimension}/{max_fps} {bitrate_kbps}kbps RequestKeyframe->keyframe={} server_text_errors={}",
        keyframe_latency
            .map(|d| format!("{:.1}ms", d.as_secs_f64() * 1000.0))
            .unwrap_or_else(|| "none".into()),
        text_errors.len()
    );
    Ok(clip)
}

fn long_page_html() -> String {
    let mut rows = String::new();
    for i in 0..140 {
        let hue = (i * 7) % 360;
        rows.push_str(&format!(
            "<div style=\"height:80px;background:hsl({hue},70%,55%);font:28px sans-serif;padding:16px;box-sizing:border-box\">PASOKON B0 TEST PAGE — row {i}</div>\n"
        ));
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>PASOKON B0 LONG PAGE</title></head><body style=\"margin:0\">{rows}</body></html>"
    )
}

async fn inner() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-6").await {
        delete_space(&spaces, &old.id).await;
    }
    let info = create_space(&spaces, "pasokon-b0-6", HashMap::new()).await?;
    let id = info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let spacesd = space.spacesd()?;
        let raw = spacesd.inner().clone();
        let (host, port) = endpoint_host_port(&spacesd.endpoint());
        let host_port = format!("{host}:{port}");
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;
        let tmp_dir = cua_home().join("tmp");
        std::fs::create_dir_all(&tmp_dir)?;

        let http_start = space.bash("cua-fixtures start http".into(), Some(60_000)).await?;
        println!("fact6: fixtures http exit={:?} out={}", http_start.exit_code, http_start.stdout.trim());
        space
            .write(
                "/home/cua/pasokon-b0-long.html".into(),
                long_page_html().into_bytes(),
            )
            .await?;
        let cp = space
            .bash(
                "sudo -n cp /home/cua/pasokon-b0-long.html /opt/cua/fixtures/web/pasokon-b0-long.html && curl -sS -m 5 -o /dev/null -w 'http=%{http_code} bytes=%{size_download}\\n' http://127.0.0.1:18080/pasokon-b0-long.html".into(),
                Some(30_000),
            )
            .await?;
        println!(
            "fact6: serve long page from fixture http exit={:?} out={} err={}",
            cp.exit_code,
            cp.stdout.trim(),
            cp.stderr.trim()
        );
        let page_url = "http://127.0.0.1:18080/pasokon-b0-long.html";

        // Isolated Chromium on the long local page.
        let (prep, _) = driver_call(
            &raw,
            "browser_prepare",
            json!({"session": "b0v", "allow_launch": true, "profile": {"mode": "isolated_new"}}),
        )
        .await
        .map_err(|e| format!("browser_prepare: {e}"))?;
        let bpid = prep.get("prepared_pid").and_then(Value::as_u64).unwrap_or(0);
        let target = prep.get("target_id").and_then(Value::as_str).unwrap_or("").to_string();
        let tab = prep.pointer("/tabs/0/tab_id").and_then(Value::as_str).unwrap_or("").to_string();
        println!("fact6: browser_prepare pid={bpid} target={}", !target.is_empty());
        let (_nav, _) = driver_call(
            &raw,
            "browser_cdp",
            json!({"session": "b0v", "target_id": target, "tab_id": tab, "method": "Page.navigate", "params": {"url": page_url}}),
        )
        .await?;
        tokio::time::sleep(Duration::from_millis(900)).await;
        let (scroll_info, _) = driver_call(
            &raw,
            "browser_cdp",
            json!({"session": "b0v", "target_id": target, "tab_id": tab, "method": "Runtime.evaluate", "params": {"expression": "JSON.stringify({title: document.title, h: document.scrollingElement.scrollHeight, wh: innerHeight})", "returnByValue": true}}),
        )
        .await?;
        println!(
            "fact6: long page state={}",
            scroll_info.pointer("/result/result/value").and_then(Value::as_str).unwrap_or("")
        );

        // Try to make the browser cover the whole screen and hide its chrome.
        let _ = space
            .bash(
                "xdotool search --onlyvisible --name 'PASOKON B0 LONG PAGE' windowactivate --sync key F11 2>/dev/null || true".into(),
                Some(15_000),
            )
            .await;
        tokio::time::sleep(Duration::from_millis(700)).await;
        if let Ok(list) = raw.windows().list_windows(pb::ListWindowsRequest::default()).await {
            let list = list.into_inner();
            for w in &list.windows {
                if w.app.as_ref().is_some_and(|a| a.pid == bpid as u32) {
                    println!(
                        "fact6: browser window fullscreen/bounds={:?} title={:?}",
                        w.bounds.as_ref().map(|b| (b.x, b.y, b.width, b.height)),
                        w.title
                    );
                    if let Some(r) = &w.r#ref
                        && let Ok(b) = raw
                            .windows()
                            .set_window_bounds(pb::SetWindowBoundsRequest {
                                window: Some(r.clone()),
                                position: Some(pb::Point { x: 0.0, y: 0.0 }),
                                width: Some(1280.0),
                                height: Some(800.0),
                            })
                            .await
                        {
                            let b = b.into_inner();
                            println!(
                                "fact6: after SetWindowBounds 0,0,1280,800 bounds={:?}",
                                b.window.as_ref().and_then(|x| x.bounds.as_ref()).map(|z| (z.x, z.y, z.width, z.height))
                            );
                        }
                }
            }
        }
        // Save one screenshot for visual check.
        if let Ok(shot) = raw
            .computer()
            .screenshot(pb::ScreenshotRequest {
                format: pb::ImageFormat::Jpeg as i32,
                quality: 70,
                max_dimension: 960,
                ..Default::default()
            })
            .await
        {
            let shot = shot.into_inner();
            let shot_path = tmp_dir.join("pasokon-b0-fact6-shot.jpg");
            std::fs::write(&shot_path, &shot.image)?;
            std::fs::remove_file(&shot_path)?;
            println!(
                "fact6: wrote and removed temporary check screenshot {} bytes",
                shot.image.len()
            );
        }

        // Scroller task keeps the page moving while streaming/screenshot benchmarks run.
        let (scroll_stop_tx, mut scroll_stop_rx) = watch::channel(false);
        let raw_scroll = raw.clone();
        let target_scroll = target.clone();
        let tab_scroll = tab.clone();
        let scroller = tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(150));
            loop {
                tokio::select! {
                    _ = scroll_stop_rx.changed() => { if *scroll_stop_rx.borrow() { break; } }
                    _ = interval.tick() => {
                        let _ = driver_call(
                            &raw_scroll,
                            "browser_cdp",
                            json!({"session": "b0v", "target_id": target_scroll, "tab_id": tab_scroll, "method": "Runtime.evaluate", "params": {"expression": "(()=>{const e=document.scrollingElement||document.documentElement;const m=Math.max(1,e.scrollHeight-innerHeight);e.scrollTop=(e.scrollTop+280)%m;return e.scrollTop;})()", "returnByValue": true}}),
                        ).await;
                    }
                }
            }
        });

        let fixture_dir = fixtures_dir();
        std::fs::create_dir_all(&fixture_dir)?;
        let configs = [
            (960u32, 12u32, 1500u32),
            (960, 12, 3000),
            (960, 12, 6000),
            (1600, 15, 1500),
            (1600, 15, 3000),
            (1600, 15, 6000),
        ];
        for (idx, (dim, fps, bitrate)) in configs.iter().enumerate() {
            let collect = idx == 0;
            match one_video_run(&raw, &host_port, *dim, *fps, *bitrate, collect).await? {
                Some(clip) if collect => {
                    let path = fixture_dir.join("clip-960.h264");
                    std::fs::write(&path, &clip)?;
                    println!(
                        "fact6: wrote {} bytes to {}; starts_annexb_startcode={} under_2MiB={}",
                        clip.len(),
                        path.display(),
                        clip.starts_with(&[0, 0, 0, 1]) || clip.starts_with(&[0, 0, 1]),
                        clip.len() < 2 * 1024 * 1024
                    );
                }
                _ => {}
            }
        }

        // JPEG via ComputerService.Screenshot, tight loop, 5s per quality.
        for quality in [70u32, 50, 35] {
            let start = Instant::now();
            let mut sizes = Vec::new();
            let mut last_image: Vec<u8> = Vec::new();
            let mut dims = (0u32, 0u32);
            while start.elapsed() < Duration::from_secs(5) {
                let shot = raw
                    .computer()
                    .screenshot(pb::ScreenshotRequest {
                        format: pb::ImageFormat::Jpeg as i32,
                        quality,
                        max_dimension: 960,
                        ..Default::default()
                    })
                    .await?
                    .into_inner();
                sizes.push(shot.image.len());
                dims = shot.image_size.map(|s| (s.width, s.height)).unwrap_or((0, 0));
                last_image = shot.image.to_vec();
            }
            let elapsed = start.elapsed().as_secs_f64();
            let count = sizes.len();
            if quality == 70 {
                let jpeg_path = tmp_dir.join("pasokon-b0-fact6-jpeg70.jpg");
                std::fs::write(&jpeg_path, &last_image)?;
                std::fs::remove_file(&jpeg_path)?;
            }
            let (n, med, p95, max) = size_stats(sizes);
            println!(
                "fact6: jpeg 960 q={quality}: images={count} seconds={elapsed:.2} ips={:.2} dims={}x{} sizes(n={n} median={med} p95={p95} max={max})",
                count as f64 / elapsed,
                dims.0,
                dims.1
            );
        }
        let _ = scroll_stop_tx.send(true);
        let _ = scroller.await;
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    inner().await
}
