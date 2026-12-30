use std::collections::HashMap;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;

use crate::common::*;
use crate::facts::maybe_delete;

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

async fn page_redraw_state(
    raw: &cua_spacesd_client::SpacesdClient,
    target: &str,
    tab: &str,
) -> Option<(u64, f64, u32, u32)> {
    let (v, _) = driver_call(
        raw,
        "browser_cdp",
        json!({"session": "b0m", "target_id": target, "tab_id": tab, "method": "Runtime.evaluate", "params": {"expression": "JSON.stringify({f: window.__frames||0, t: performance.now(), w: innerWidth, h: innerHeight, cw: document.getElementById('c')?.width||0, ch: document.getElementById('c')?.height||0})", "returnByValue": true}}),
    )
    .await
    .ok()?;
    let s = v.pointer("/result/result/value").and_then(Value::as_str)?;
    let parsed: Value = serde_json::from_str(s).ok()?;
    Some((
        parsed.get("f").and_then(Value::as_u64).unwrap_or(0),
        parsed.get("t").and_then(Value::as_f64).unwrap_or(0.0),
        parsed.get("cw").and_then(Value::as_u64).unwrap_or(0) as u32,
        parsed.get("ch").and_then(Value::as_u64).unwrap_or(0) as u32,
    ))
}

async fn one_run(
    raw: &cua_spacesd_client::SpacesdClient,
    host_port: &str,
    label: &str,
    cfg: (u32, u32, u32),
    target: &str,
    tab: &str,
) -> Result<usize, Box<dyn std::error::Error>> {
    let (max_dimension, max_fps, bitrate_kbps) = cfg;
    let before = page_redraw_state(raw, target, tab).await;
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
    let (tx, mut rx) = mpsc::unbounded_channel::<Option<(Instant, bool, usize)>>();
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let reader = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = stop_rx.changed() => { if *stop_rx.borrow() { break; } }
                msg = ws.next() => {
                    match msg {
                        Some(Ok(Message::Binary(b))) => {
                            if let Ok(f) = parse_binary_video(&b) {
                                let _ = tx.send(Some((Instant::now(), f.keyframe, f.size)));
                            }
                        }
                        Some(Ok(_)) => {}
                        Some(Err(_)) | None => break,
                    }
                }
            }
        }
    });
    let run_start = Instant::now();
    let deadline = run_start + Duration::from_secs(20);
    let mut key_sizes = Vec::new();
    let mut other_sizes = Vec::new();
    let mut over = 0usize;
    let mut total_bytes = 0usize;
    let mut requested = false;
    let mut req_at: Option<Instant> = None;
    let mut latency: Option<f64> = None;
    let mut first_frame: Option<Instant> = None;
    let mut last_frame: Option<Instant> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Some(Some((ts, keyframe, size))) => {
                        if first_frame.is_none() { first_frame = Some(ts); }
                        last_frame = Some(ts);
                        total_bytes += size;
                        if size > 184_320 { over += 1; }
                        if keyframe {
                            if let Some(ra) = req_at
                                && ts >= ra
                            {
                                latency = Some(ts.duration_since(ra).as_secs_f64() * 1000.0);
                                req_at = None;
                            }
                            key_sizes.push(size);
                        } else {
                            other_sizes.push(size);
                        }
                    }
                    Some(None) => {}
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
    let _ = stop_tx.send(true);
    let _ = reader.await;
    let _ = raw
        .stream()
        .close_media(pb::CloseMediaRequest {
            media_session_id: sid.clone(),
        })
        .await;
    let after = page_redraw_state(raw, target, tab).await;
    let wall = run_start.elapsed().as_secs_f64();
    let frames = key_sizes.len() + other_sizes.len();
    let page_fps = match (before, after) {
        (Some((f1, t1, _, _)), Some((f2, t2, _, _))) if t2 > t1 => {
            ((f2 - f1) as f64) / ((t2 - t1) / 1000.0)
        }
        _ => 0.0,
    };
    let frame_span = first_frame
        .zip(last_frame)
        .map(|(a, b)| b.duration_since(a).as_secs_f64())
        .unwrap_or(0.0);
    let key = size_stats(key_sizes);
    let other = size_stats(other_sizes);
    let canvas = after.map(|x| (x.2, x.3)).unwrap_or((0, 0));
    println!(
        "fact6c: {label}: negotiated codec={} wire={} fps_cap={} dim_cap={} bitrate={} geometry={:?}",
        resp.codec,
        resp.wire_version,
        resp.max_fps,
        resp.max_dimension,
        resp.bitrate_kbps,
        resp.geometry
            .as_ref()
            .and_then(|g| g.frame_size.as_ref())
            .map(|s| (s.width, s.height))
    );
    println!(
        "fact6c: {label}: frames={frames} keyframes={} wall_seconds={wall:.2} fps={:.2} frame_span={frame_span:.2}s page_redraw_fps={page_fps:.1} (page canvas {}x{})",
        key.0,
        frames as f64 / wall.max(0.001),
        canvas.0,
        canvas.1
    );
    println!(
        "fact6c: {label}: key(n={} median={} p95={} max={}) other(n={} median={} p95={} max={}) over_184320={over} total_bytes={total_bytes} avg_kbps={:.0} RequestKeyframe->keyframe={}",
        key.0,
        key.1,
        key.2,
        key.3,
        other.0,
        other.1,
        other.2,
        other.3,
        total_bytes as f64 * 8.0 / wall.max(0.001) / 1000.0,
        latency
            .map(|ms| format!("{ms:.1}ms"))
            .unwrap_or_else(|| "none".into())
    );
    Ok(over)
}

async fn inner() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-6c").await {
        delete_space(&spaces, &old.id).await;
    }
    let outcome = create_space(&spaces, "pasokon-b0-6c", HashMap::new()).await?;
    let id = outcome.info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let spacesd = space.spacesd()?;
        let raw = spacesd.inner().clone();
        let (host, port) = endpoint_host_port(&spacesd.endpoint());
        let host_port = format!("{host}:{port}");
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;
        let f = space.bash("cua-fixtures start http".into(), Some(60_000)).await?;
        println!("fact6c: fixtures http exit={:?} out={}", f.exit_code, f.stdout.trim());
        let html = r#"<!doctype html><html><head><meta charset="utf-8"><title>PASOKON B0 FULL MOTION</title><style>html,body{margin:0;padding:0;overflow:hidden;background:#000}canvas{display:block;width:100vw;height:100vh}</style></head><body><canvas id="c"></canvas><script>
const c=document.getElementById('c');const ctx=c.getContext('2d');
const off=document.createElement('canvas');const octx=off.getContext('2d');
let cols=0,rows=0,buf=null,img=null,seed=0x12345678;
window.__frames=0;
function rnd(){seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed>>>24;}
function resize(){
  c.width=innerWidth;c.height=innerHeight;
  cols=Math.ceil(c.width/8);rows=Math.ceil(c.height/8);
  off.width=cols;off.height=rows;
  buf=new Uint32Array(cols*rows);img=new ImageData(new Uint8ClampedArray(buf.buffer),cols,rows);
}
resize();addEventListener('resize',resize);
function frame(ts){
  for(let i=0;i<buf.length;i++){
    const r=(rnd()+(ts|0))&255;const g=(rnd()+((ts*3)|0))&255;const b=(rnd()+((ts*7)|0))&255;
    buf[i]=(255<<24)|(b<<16)|(g<<8)|r;
  }
  octx.putImageData(img,0,0);
  ctx.imageSmoothingEnabled=false;
  ctx.drawImage(off,0,0,c.width,c.height);
  window.__frames++;
  requestAnimationFrame(frame);
}
requestAnimationFrame(frame);
</script></body></html>"#;
        space
            .write("/home/cua/pasokon-b0-fullmotion.html".into(), html.as_bytes().to_vec())
            .await?;
        let cp = space
            .bash(
                "sudo -n cp /home/cua/pasokon-b0-fullmotion.html /opt/cua/fixtures/web/pasokon-b0-fullmotion.html && curl -sS -m 5 -o /dev/null -w 'http=%{http_code} bytes=%{size_download}\\n' http://127.0.0.1:18080/pasokon-b0-fullmotion.html".into(),
                Some(30_000),
            )
            .await?;
        println!(
            "fact6c: serve full-motion page exit={:?} out={} err={}",
            cp.exit_code,
            cp.stdout.trim(),
            cp.stderr.trim()
        );
        let url = "http://127.0.0.1:18080/pasokon-b0-fullmotion.html";
        let (prep, _) = driver_call(
            &raw,
            "browser_prepare",
            json!({"session": "b0m", "allow_launch": true, "profile": {"mode": "isolated_new"}}),
        )
        .await
        .map_err(|e| format!("browser_prepare: {e}"))?;
        let bpid = prep.get("prepared_pid").and_then(Value::as_u64).unwrap_or(0);
        let target = prep.get("target_id").and_then(Value::as_str).unwrap_or("").to_string();
        let tab = prep.pointer("/tabs/0/tab_id").and_then(Value::as_str).unwrap_or("").to_string();
        let _ = driver_call(
            &raw,
            "browser_cdp",
            json!({"session": "b0m", "target_id": target, "tab_id": tab, "method": "Page.navigate", "params": {"url": url}}),
        )
        .await?;
        tokio::time::sleep(Duration::from_millis(900)).await;
        let _ = space
            .bash(
                "xdotool search --onlyvisible --name 'PASOKON B0 FULL MOTION' windowactivate --sync key F11 2>/dev/null || true".into(),
                Some(15_000),
            )
            .await;
        tokio::time::sleep(Duration::from_millis(800)).await;
        if let Ok(list) = raw.windows().list_windows(pb::ListWindowsRequest::default()).await {
            let list = list.into_inner();
            for w in &list.windows {
                if w.app.as_ref().is_some_and(|a| a.pid == bpid as u32) {
                    println!(
                        "fact6c: browser window bounds={:?} title={:?}",
                        w.bounds.as_ref().map(|b| (b.x, b.y, b.width, b.height)),
                        w.title
                    );
                }
            }
        }
        let state = page_redraw_state(&raw, &target, &tab).await;
        println!("fact6c: page state before runs: {state:?}");

        let mut runs = Vec::new();
        let cfg1 = (960u32, 12u32, 1500u32);
        let cfg2 = (1600u32, 15u32, 3000u32);
        for (name, (dim, fps, br)) in [("base", cfg1), ("base", cfg2)] {
            let label = format!("{dim}/{fps} {br}kbps {name}");
            let over = one_run(&raw, &host_port, &label, (dim, fps, br), &target, &tab).await?;
            runs.push((dim, fps, br, over));
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        // Repeat any setting that produced a frame over 184320 bytes, at half bitrate.
        let repeats: Vec<(u32, u32, u32)> = runs
            .iter()
            .filter(|(_, _, _, over)| *over > 0)
            .map(|(d, f, b, _)| (*d, *f, (*b / 2).max(250)))
            .collect();
        for (dim, fps, br) in repeats {
            let label = format!("{dim}/{fps} {br}kbps half-bitrate-repeat");
            let _ = one_run(&raw, &host_port, &label, (dim, fps, br), &target, &tab).await?;
        }
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    inner().await
}
