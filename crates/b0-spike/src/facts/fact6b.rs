use std::collections::HashMap;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

use crate::common::*;
use crate::facts::maybe_delete;

type Sink = SplitSink<WsStream, Message>;
type Reader = tokio::sync::mpsc::UnboundedReceiver<Ev>;

enum Ev {
    Key(Instant),
    Data,
    Text,
    Closed,
}

fn spawn_reader(stream: SplitStream<WsStream>) -> Reader {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut stream = stream;
        while let Some(msg) = stream.next().await {
            match msg {
                Ok(Message::Binary(b)) => {
                    if let Ok(f) = parse_binary_video(&b) {
                        let ev = if f.keyframe {
                            Ev::Key(Instant::now())
                        } else {
                            Ev::Data
                        };
                        if tx.send(ev).is_err() {
                            break;
                        }
                    }
                }
                Ok(Message::Text(t)) => {
                    let _ = t;
                    if tx.send(Ev::Text).is_err() {
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => {
                    let _ = tx.send(Ev::Closed);
                    break;
                }
            }
        }
        let _ = tx.send(Ev::Closed);
    });
    rx
}

async fn open(
    raw: &cua_spacesd_client::SpacesdClient,
    host_port: &str,
) -> Result<(pb::OpenMediaResponse, Sink, Reader), Box<dyn std::error::Error>> {
    let resp = raw
        .stream()
        .open_media(pb::OpenMediaRequest {
            target: Some(pb::MediaTarget {
                target: Some(pb::media_target::Target::DisplayId("primary".into())),
            }),
            codecs: vec![pb::MediaCodec::H264 as i32],
            max_fps: 12,
            max_dimension: 960,
            bitrate_kbps: 1500,
            policy: pb::SessionPolicy::ViewOnly as i32,
            ..Default::default()
        })
        .await?
        .into_inner();
    let ws = ws_connect(host_port, &resp.ws_path)
        .await
        .map_err(|e| e.to_string())?;
    let (sink, stream) = ws.split();
    let rx = spawn_reader(stream);
    Ok((resp, sink, rx))
}

async fn wait_key(rx: &mut Reader, limit: Duration) -> Option<Duration> {
    let started = Instant::now();
    let deadline = started + limit;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        match timeout(left, rx.recv()).await {
            Ok(Some(Ev::Key(at))) => return Some(at.saturating_duration_since(started)),
            Ok(Some(Ev::Data)) | Ok(Some(Ev::Text)) => continue,
            Ok(Some(Ev::Closed)) | Ok(None) => return None,
            Err(_) => return None,
        }
    }
}

async fn drain(rx: &mut Reader) {
    while rx.try_recv().is_ok() {}
}

fn ms_option(d: Option<Duration>) -> String {
    d.map(|d| format!("{:.1}", d.as_secs_f64() * 1000.0))
        .unwrap_or_else(|| "none_within_5s".into())
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-6b").await {
        delete_space(&spaces, &old.id).await;
    }
    let outcome = create_space(&spaces, "pasokon-b0-6b", HashMap::new()).await?;
    let id = outcome.info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let spacesd = space.spacesd()?;
        let raw = spacesd.inner().clone();
        let (host, port) = endpoint_host_port(&spacesd.endpoint());
        let host_port = format!("{host}:{port}");
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;
        tokio::time::sleep(Duration::from_secs(3)).await;

        // 1. Attach and wait until no frame arrives for 2s (hard cap 20s).
        let t_attach = Instant::now();
        let (media, mut sink, mut rx) = open(&raw, &host_port).await?;
        let sid = media.media_session_id.clone();
        let hard_deadline = Instant::now() + Duration::from_secs(20);
        let mut frames_at_attach = 0usize;
        let mut keys_at_attach = 0usize;
        let mut first_key_ms: Option<f64> = None;
        let mut last_frame_at: Option<Instant> = None;
        let mut still = false;
        while Instant::now() < hard_deadline {
            let quiet_left = last_frame_at
                .map(|t| Duration::from_millis(2000).saturating_sub(t.elapsed()))
                .unwrap_or_else(|| Duration::from_millis(2000));
            let cap = hard_deadline.saturating_duration_since(Instant::now());
            let wait = if last_frame_at.is_some() { quiet_left.min(cap) } else { cap };
            if wait.is_zero() {
                still = last_frame_at.is_some();
                break;
            }
            match timeout(wait, rx.recv()).await {
                Ok(Some(Ev::Key(at))) => {
                    frames_at_attach += 1;
                    keys_at_attach += 1;
                    if first_key_ms.is_none() {
                        first_key_ms = Some(at.duration_since(t_attach).as_secs_f64() * 1000.0);
                    }
                    last_frame_at = Some(Instant::now());
                }
                Ok(Some(Ev::Data)) => {
                    frames_at_attach += 1;
                    last_frame_at = Some(Instant::now());
                }
                Ok(Some(Ev::Text)) => {}
                Ok(Some(Ev::Closed)) | Ok(None) => break,
                Err(_) => {
                    if last_frame_at.is_some() {
                        still = true;
                        break;
                    }
                    // no frame at all yet: keep waiting until hard deadline
                }
            }
        }
        println!(
            "fact6b: 1. attach first_keyframe_ms={} frames_during_settle={frames_at_attach} keyframes={keys_at_attach} frames_stopped={still} settle_wait_ms={:.0}",
            first_key_ms.map(|m| format!("{m:.1}")).unwrap_or_else(|| "none".into()),
            t_attach.elapsed().as_secs_f64() * 1000.0
        );
        drain(&mut rx).await;

        // 1b. Count frames in 10s with no request.
        let count_start = Instant::now();
        let mut frames_10s = 0usize;
        let mut keys_10s = 0usize;
        let mut last_seen: Option<Duration> = None;
        while count_start.elapsed() < Duration::from_secs(10) {
            let left = Duration::from_secs(10).saturating_sub(count_start.elapsed());
            match timeout(left, rx.recv()).await {
                Ok(Some(Ev::Key(_))) => {
                    frames_10s += 1;
                    keys_10s += 1;
                    last_seen = Some(count_start.elapsed());
                }
                Ok(Some(Ev::Data)) => {
                    frames_10s += 1;
                    last_seen = Some(count_start.elapsed());
                }
                Ok(Some(Ev::Text)) => {}
                Ok(Some(Ev::Closed)) | Ok(None) | Err(_) => break,
            }
        }
        println!(
            "fact6b: 1. no-request 10s: frames={frames_10s} keyframes={keys_10s} fps={:.2} last_frame_at={}",
            frames_10s as f64 / 10.0,
            last_seen.map(|d| format!("{:.2}s", d.as_secs_f64())).unwrap_or_else(|| "none".into())
        );

        // 2. StreamService.RequestKeyframe RPC, 5 tries 3s apart.
        let mut rpc_ok_count = 0usize;
        for i in 1..=5 {
            drain(&mut rx).await;
            let t_rpc = Instant::now();
            let rpc = raw
                .stream()
                .request_keyframe(pb::RequestKeyframeRequest {
                    media_session_id: sid.clone(),
                })
                .await;
            let rpc_ms = t_rpc.elapsed().as_secs_f64() * 1000.0;
            let got = wait_key(&mut rx, Duration::from_secs(5)).await;
            if got.is_some() {
                rpc_ok_count += 1;
            }
            println!(
                "fact6b: 2. RequestKeyframe RPC try{i}: rpc_ms={rpc_ms:.1} rpc_ok={} keyframe_ms={}",
                rpc.is_ok(),
                ms_option(got)
            );
            if i < 5 {
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
        println!("fact6b: 2. summary keyframes_from_rpc={rpc_ok_count}/5");

        // 3. Media socket text message, only if RPC gave no frame at all.
        if rpc_ok_count == 0 {
            for i in 1..=5 {
                drain(&mut rx).await;
                let msg = json!({"type": "request_keyframe", "payload": {"session_id": sid}});
                let t_send = Instant::now();
                let sent = sink
                    .send(Message::Text(msg.to_string().into()))
                    .await
                    .is_ok();
                let got = wait_key(&mut rx, Duration::from_secs(5)).await;
                println!(
                    "fact6b: 3. media-socket request_keyframe try{i}: send_ok={sent} keyframe_ms={}",
                    ms_option(got)
                );
                let _ = t_send;
                if i < 5 {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
            }
        } else {
            println!("fact6b: 3. skipped: RPC in step 2 produced key frames");
        }

        // 4. Close session and reopen fresh on the same still screen, 3 times.
        let _ = raw
            .stream()
            .close_media(pb::CloseMediaRequest {
                media_session_id: sid.clone(),
            })
            .await;
        drop(sink);
        drop(rx);
        tokio::time::sleep(Duration::from_millis(400)).await;
        for i in 1..=3 {
            let t_open = Instant::now();
            let (m, sink, mut rx) = open(&raw, &host_port).await?;
            let got = wait_key(&mut rx, Duration::from_secs(5)).await;
            let total_ms = t_open.elapsed().as_secs_f64() * 1000.0;
            let from_media = got.unwrap_or_else(|| t_open.elapsed());
            println!(
                "fact6b: 4. reopen try{i}: open_to_first_keyframe_ms={:.1} open_rpc_ms={total_ms:.1} (keyframe is from attach start)",
                from_media.as_secs_f64() * 1000.0
            );
            let _ = raw
                .stream()
                .close_media(pb::CloseMediaRequest {
                    media_session_id: m.media_session_id.clone(),
                })
                .await;
            drop(sink);
            drop(rx);
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}
