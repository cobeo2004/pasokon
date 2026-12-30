use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::common::*;
use crate::facts::maybe_delete;

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let sampler = LsofSampler::start("fact2");
    let result = inner().await;
    sampler.stop("fact2").print();
    result
}

async fn inner() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-2").await {
        delete_space(&spaces, &old.id).await;
    }
    let t0 = Instant::now();
    let outcome = create_space(&spaces, "pasokon-b0-2", HashMap::new()).await?;
    let create_elapsed = t0.elapsed();
    let info = outcome.info.clone();
    let id = info.id.clone();
    let result = async {
        println!("fact2: space id={} name={} image={}", info.id, info.name, info.image);
        println!("fact2: requested image={IMAGE_DIGEST}");
        match &outcome.digest_error {
            None => println!("fact2: digest accepted=yes"),
            Some(e) => {
                println!("fact2: digest accepted=no");
                println!("fact2: digest error={e}");
                println!("fact2: fallback image={IMAGE_TAG}");
            }
        }
        println!("fact2: create returned after {:.2?}", create_elapsed);
        let space = spaces.space(id.clone()).await?;
        let spacesd = space.spacesd()?;
        let raw = spacesd.inner().clone();
        let t_wait = Instant::now();
        let ready = raw.wait_desktop_ready(Duration::from_secs(120)).await?;
        let wait_elapsed = t_wait.elapsed();
        let total = t0.elapsed();
        println!(
            "fact2: wait_desktop_ready ready={} reported={} in {:.2?}; create-to-desktop-ready={:.2?} (first run)",
            ready.ready, ready.reported, wait_elapsed, total
        );

        let (host, port) = endpoint_host_port(&spacesd.endpoint());
        let creds_path = cua_home().join("spaces-credentials.json");
        let creds: Value = serde_json::from_str(&std::fs::read_to_string(&creds_path)?)?;
        let file_token = creds
            .get(&id)
            .and_then(|v| v.get("token"))
            .and_then(Value::as_str);
        println!(
            "fact2: spacesd endpoint={} host={} port={} route={:?}",
            spacesd.endpoint(),
            host,
            port,
            spacesd.route().await
        );
        println!(
            "fact2: token from SDK matches spaces-credentials.json={} ; credentials entry has url={}",
            file_token == raw.token(),
            creds.get(&id).and_then(|v| v.get("url")).is_some()
        );
        println!(
            "fact2: web_socket_headers={:?}",
            space.websocket_headers().await?
        );

        let tag = host_tag(&std::env::var("CUA_HOME")?);
        let (_, label_containers, _) = sh(&format!(
            "docker ps -a --filter label=ai.cua.home={tag} --format '{{{{.Names}}}}'"
        ));
        let names: Vec<&str> = label_containers.lines().filter(|l| !l.trim().is_empty()).collect();
        println!(
            "fact2: CUA_SECURE_DEFAULT={} containers with our home label={names:?} helper_present={}",
            std::env::var("CUA_SECURE_DEFAULT").unwrap_or_else(|_| "unset".into()),
            names.iter().any(|n| n.contains("cua-runsc-helper"))
        );
        let cid = docker_container_id(&tag, "pasokon-b0-2")
            .ok_or("no container found with ai.cua.home label")?;
        println!("fact2: container id={cid} label_home={tag}");
        let insp = docker_inspect_json(&cid)?;
        let memory = insp.pointer("/HostConfig/Memory").cloned().unwrap_or(Value::Null);
        let runtime = insp.pointer("/HostConfig/Runtime").cloned().unwrap_or(Value::Null);
        let nano_cpus = insp.pointer("/HostConfig/NanoCpus").cloned().unwrap_or(Value::Null);
        println!("fact2: HostConfig.Memory={memory} (expect 2147483648)");
        println!("fact2: HostConfig.Runtime={runtime} (expect runc)");
        println!("fact2: HostConfig.NanoCpus={nano_cpus}");
        println!(
            "fact2: container Config.Image={} container Image={}",
            insp.pointer("/Config/Image").and_then(Value::as_str).unwrap_or(""),
            insp.pointer("/Image").and_then(Value::as_str).unwrap_or("")
        );
        let mut ports = Vec::new();
        let mut all_loopback = true;
        if let Some(bindings) = insp.pointer("/HostConfig/PortBindings").and_then(Value::as_object) {
            for (container_port, value) in bindings {
                if let Some(arr) = value.as_array() {
                    for b in arr {
                        let ip = b.get("HostIp").and_then(Value::as_str).unwrap_or("");
                        let hp = b.get("HostPort").and_then(Value::as_str).unwrap_or("");
                        if ip != "127.0.0.1" {
                            all_loopback = false;
                        }
                        ports.push(format!("{ip}:{hp}->{container_port}"));
                    }
                }
            }
        }
        ports.sort();
        println!("fact2: published ports={ports:?}");
        println!("fact2: every published port bound to 127.0.0.1={all_loopback}");
        println!("fact2: docker stats memory now={}", docker_stats_mem(&cid));

        let t_stop = Instant::now();
        spaces.stop(id.clone()).await?;
        let stop_elapsed = t_stop.elapsed();
        let t_start = Instant::now();
        spaces.start(id.clone()).await?;
        let start_rpc = t_start.elapsed();
        let space2 = spaces.space(id.clone()).await?;
        let raw2 = space2.spacesd()?.inner().clone();
        let t_ready = Instant::now();
        raw2.wait_desktop_ready(Duration::from_secs(120)).await?;
        let ready_after_start = t_ready.elapsed();
        let start_to_ready = t_start.elapsed();
        println!(
            "fact2: second run stop={:.2?} start_rpc={:.2?} wait_desktop_ready={:.2?} start-to-desktop-ready={:.2?}",
            stop_elapsed, start_rpc, ready_after_start, start_to_ready
        );
        Ok(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}
