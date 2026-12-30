use std::collections::HashMap;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use serde_json::Value;

use crate::common::*;
use crate::facts::maybe_delete;

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let sampler = LsofSampler::start("fact4");
    let result = inner().await;
    sampler.stop("fact4").print();
    result
}

fn find_form(windows: &[pb::WindowInfo], title: &str) -> Option<pb::WindowInfo> {
    windows.iter().find(|w| w.title.contains(title)).cloned()
}

async fn inner() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-4").await {
        delete_space(&spaces, &old.id).await;
    }
    let outcome = create_space(&spaces, "pasokon-b0-4", HashMap::new()).await?;
    let info = outcome.info.clone();
    let id = info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let raw = space.spacesd()?.inner().clone();
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;
        let tag = host_tag(&std::env::var("CUA_HOME")?);
        let cid = docker_container_id(&tag, "pasokon-b0-4").ok_or("no container")?;
        let path = "/home/cua/pasokon-b0-persist.txt";
        let marker = "pasokon-b0-persist-marker\n";
        space
            .write(path.to_string(), marker.as_bytes().to_vec())
            .await?;
        let got = raw.download(path).await?;
        println!(
            "fact4: wrote {path} via Space.write; read back via ReadFile={:?}",
            String::from_utf8_lossy(&got)
        );
        let fixture = space
            .bash("cua-fixtures start form".into(), Some(60_000))
            .await?;
        println!(
            "fact4: open app window fixture: exit={:?} out={}",
            fixture.exit_code,
            fixture.stdout.trim()
        );
        let mut form = None;
        for _ in 0..40 {
            let list = raw
                .windows()
                .list_windows(pb::ListWindowsRequest::default())
                .await?
                .into_inner();
            form = find_form(&list.windows, "CUA Fixture Form");
            if form.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let form = form.ok_or("form window not found")?;
        let title = form.title.clone();
        println!(
            "fact4: window before power ops title={:?} pid={:?}",
            form.title,
            form.app.as_ref().map(|a| a.pid)
        );

        tokio::time::sleep(Duration::from_secs(1)).await;
        println!("fact4: memory before suspend: {}", docker_stats_mem(&cid));
        spaces.suspend(id.clone()).await?;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let insp = docker_inspect_json(&cid)?;
        println!(
            "fact4: during suspend status={} paused={} memory={}",
            insp.pointer("/State/Status").and_then(Value::as_str).unwrap_or(""),
            insp.pointer("/State/Paused").and_then(Value::as_bool).unwrap_or(false),
            docker_stats_mem(&cid)
        );
        let t = Instant::now();
        spaces.start(id.clone()).await?;
        let start_rpc = t.elapsed();
        let space2 = spaces.space(id.clone()).await?;
        let raw2 = space2.spacesd()?.inner().clone();
        raw2.wait_desktop_ready(Duration::from_secs(120)).await?;
        let total = t.elapsed();
        let file_same = raw2.download(path).await?.as_ref() == marker.as_bytes();
        let list = raw2
            .windows()
            .list_windows(pb::ListWindowsRequest::default())
            .await?
            .into_inner();
        let window = find_form(&list.windows, &title);
        println!(
            "fact4: suspend->start file_same={} window_present={} start_rpc={:.2?} wait_total={:.2?} memory={}",
            file_same,
            window.is_some(),
            start_rpc,
            total,
            docker_stats_mem(&cid)
        );
        if let Some(w) = &window {
            println!(
                "fact4: window after suspend->start title={:?} pid={:?}",
                w.title,
                w.app.as_ref().map(|a| a.pid)
            );
        }

        tokio::time::sleep(Duration::from_secs(1)).await;
        println!("fact4: memory before Cua stop: {}", docker_stats_mem(&cid));
        let stop_report = spaces.stop(id.clone()).await?;
        println!(
            "fact4: Cua Spaces::stop report power={} state={} message={}",
            stop_report.power, stop_report.state, stop_report.message
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
        let insp = docker_inspect_json(&cid)?;
        println!(
            "fact4: during Cua stop status={} paused={} memory={}",
            insp.pointer("/State/Status").and_then(Value::as_str).unwrap_or(""),
            insp.pointer("/State/Paused").and_then(Value::as_bool).unwrap_or(false),
            docker_stats_mem(&cid)
        );
        let t = Instant::now();
        spaces.start(id.clone()).await?;
        let start_rpc = t.elapsed();
        let space3 = spaces.space(id.clone()).await?;
        let raw3 = space3.spacesd()?.inner().clone();
        raw3.wait_desktop_ready(Duration::from_secs(120)).await?;
        let total = t.elapsed();
        let file_same = raw3.download(path).await?.as_ref() == marker.as_bytes();
        let list = raw3
            .windows()
            .list_windows(pb::ListWindowsRequest::default())
            .await?
            .into_inner();
        let window = find_form(&list.windows, &title);
        println!(
            "fact4: Cua stop->start file_same={} window_present={} start_rpc={:.2?} wait_total={:.2?} memory={}",
            file_same,
            window.is_some(),
            start_rpc,
            total,
            docker_stats_mem(&cid)
        );

        tokio::time::sleep(Duration::from_secs(1)).await;
        println!("fact4: memory before real docker stop: {}", docker_stats_mem(&cid));
        let (code, out, err) = sh(&format!("docker stop -t 10 {cid}"));
        println!("fact4: docker stop exit={code} out={} err={}", out.trim(), err.trim());
        tokio::time::sleep(Duration::from_secs(1)).await;
        let insp = docker_inspect_json(&cid)?;
        println!(
            "fact4: during real stop status={} paused={} memory={}",
            insp.pointer("/State/Status").and_then(Value::as_str).unwrap_or(""),
            insp.pointer("/State/Paused").and_then(Value::as_bool).unwrap_or(false),
            docker_stats_mem(&cid)
        );
        let t = Instant::now();
        let start_report = spaces.start(id.clone()).await?;
        let start_rpc = t.elapsed();
        println!(
            "fact4: Cua Spaces::start after real stop report power={} state={}",
            start_report.power, start_report.state
        );
        let space4 = spaces.space(id.clone()).await?;
        let raw4 = space4.spacesd()?.inner().clone();
        raw4.wait_desktop_ready(Duration::from_secs(120)).await?;
        let total = t.elapsed();
        let file_same = raw4.download(path).await?.as_ref() == marker.as_bytes();
        let list = raw4
            .windows()
            .list_windows(pb::ListWindowsRequest::default())
            .await?
            .into_inner();
        let window = find_form(&list.windows, &title);
        println!(
            "fact4: real stop->start file_same={} window_present={} start_rpc={:.2?} wait_total={:.2?} memory={}",
            file_same,
            window.is_some(),
            start_rpc,
            total,
            docker_stats_mem(&cid)
        );
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}
