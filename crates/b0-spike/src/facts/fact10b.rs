use std::collections::HashMap;
use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use serde_json::Value;

use crate::common::*;

fn trim(s: &str, n: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= n {
        s
    } else {
        s.chars().take(n).collect::<String>() + "..."
    }
}

fn containers_with_label(home_tag: &str) -> Vec<(String, String, String, String)> {
    let (_, out, _) = sh(&format!(
        "docker ps -a --filter label=ai.cua.home={home_tag} --format '{{{{.ID}}}}\t{{{{.Names}}}}'"
    ));
    let mut rows = Vec::new();
    for line in out.lines() {
        let Some((id, name)) = line.split_once('\t') else {
            continue;
        };
        let Ok(insp) = docker_inspect_json(id) else {
            continue;
        };
        let kind = insp
            .pointer("/Config/Labels/ai.cua.kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let image = insp
            .pointer("/Config/Image")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        rows.push((id.to_string(), name.to_string(), image, kind));
    }
    rows
}

fn labeled_networks(home_tag: &str) -> Vec<(String, String)> {
    let (_, out, _) = sh(&format!(
        "docker network ls --filter label=ai.cua.home={home_tag} --format '{{{{.ID}}}}\t{{{{.Name}}}}'"
    ));
    out.lines()
        .filter_map(|l| {
            let (id, name) = l.split_once('\t')?;
            Some((id.to_string(), name.to_string()))
        })
        .collect()
}

fn container_ip(cid: &str) -> Option<String> {
    let (_, out, _) = sh(&format!(
        "docker inspect {cid} --format '{{{{range .NetworkSettings.Networks}}}}{{{{.IPAddress}}}} {{{{end}}}}'"
    ));
    out.split_whitespace()
        .find(|s| !s.is_empty())
        .map(str::to_string)
}

fn container_host_port(cid: &str) -> Option<String> {
    let (_, out, _) = sh(&format!(
        "docker inspect {cid} --format '{{{{range (index .HostConfig.PortBindings \"3211/tcp\")}}}}{{{{.HostIp}}}}:{{{{.HostPort}}}} {{{{end}}}}'"
    ));
    out.split_whitespace().next().map(str::to_string)
}

async fn run_probes(
    space: &cua_sdk::Space,
    targets: &[(&str, &str, u16)],
) -> Result<Vec<(String, bool)>, Box<dyn std::error::Error>> {
    let mut script = r#"python3 - <<'PY'
import json, socket
def probe(host, port, label):
    out = {"target": label, "host": host, "port": port}
    try:
        out["resolved"] = socket.gethostbyname(host)
    except Exception as e:
        out["resolved"] = None
        out["dns_error"] = str(e)
    try:
        addr = out["resolved"] or host
        s = socket.create_connection((addr, port), timeout=2)
        s.settimeout(1)
        try:
            out["banner"] = s.recv(64).decode("utf-8", "replace").strip()
        except Exception as e:
            out["banner_error"] = str(e)
        s.close()
        out["tcp_open"] = True
    except Exception as e:
        out["tcp_open"] = False
        out["error"] = str(e)
    print("PROBE " + json.dumps(out, sort_keys=True))
"#
    .to_string();
    for (label, host, port) in targets {
        script.push_str(&format!("probe({host:?}, {port}, {label:?})\n"));
    }
    script.push_str("PY\n");
    let out = space.bash(script, Some(30_000)).await?;
    let mut results = Vec::new();
    for line in out.stdout.lines() {
        if let Some(rest) = line.strip_prefix("PROBE ") {
            println!("fact10b: probe: {}", trim(rest, 420));
            if let Ok(v) = serde_json::from_str::<Value>(rest) {
                let label = v
                    .get("target")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let open = v.get("tcp_open").and_then(Value::as_bool).unwrap_or(false);
                results.push((label, open));
            }
        }
    }
    if !out.stderr.trim().is_empty() {
        println!("fact10b: probe stderr: {}", trim(&out.stderr, 300));
    }
    Ok(results)
}

async fn ready_time(
    spaces: &cua_sdk::Spaces,
    name: &str,
) -> Result<(String, cua_sdk::SpaceInfo, f64), Box<dyn std::error::Error>> {
    let t = Instant::now();
    let outcome = create_space(spaces, name, HashMap::new()).await?;
    let id = outcome.info.id.clone();
    let space = spaces.space(id.clone()).await?;
    let raw = space.spacesd()?.inner().clone();
    raw.wait_desktop_ready(Duration::from_secs(180)).await?;
    let elapsed = t.elapsed().as_secs_f64();
    Ok((id, space.info(), elapsed))
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    for name in ["pasokon-b0-10a", "pasokon-b0-10b", "pasokon-b0-10d"] {
        if let Some(old) = find_space(&spaces, name).await {
            delete_space(&spaces, &old.id).await;
        }
    }
    let home = std::env::var("CUA_HOME")?;
    let tag = host_tag(&home);
    println!(
        "fact10b: CUA_HOME={home} home_tag={tag} CUA_SECURE_DEFAULT={}",
        std::env::var("CUA_SECURE_DEFAULT").unwrap_or_else(|_| "unset".into())
    );

    // Host listeners: one loopback-only, one 0.0.0.0.
    let l_loop = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let loop_port = l_loop.local_addr()?.port();
    tokio::spawn(async move {
        loop {
            if let Ok((mut s, _)) = l_loop.accept().await {
                use tokio::io::AsyncWriteExt;
                let _ = s.write_all(b"pasokon-b0-host-loop\n").await;
            }
        }
    });
    let l_any = tokio::net::TcpListener::bind("0.0.0.0:0").await?;
    let any_port = l_any.local_addr()?.port();
    tokio::spawn(async move {
        loop {
            if let Ok((mut s, _)) = l_any.accept().await {
                use tokio::io::AsyncWriteExt;
                let _ = s.write_all(b"pasokon-b0-host-any\n").await;
            }
        }
    });
    println!("fact10b: host listeners on 127.0.0.1:{loop_port} and 0.0.0.0:{any_port}");

    // Step 1: two Spaces A and B with default secure network settings.
    let (id_a, info_a, ready_a) = ready_time(&spaces, "pasokon-b0-10a").await?;
    let (id_b, info_b, ready_b) = ready_time(&spaces, "pasokon-b0-10b").await?;
    println!(
        "fact10b: 1. both ready: A={} ready_in={ready_a:.2}s power={} B={} ready_in={ready_b:.2}s power={}",
        info_a.name, info_a.power_state, info_b.name, info_b.power_state
    );
    let containers = containers_with_label(&tag);
    let helper = containers
        .iter()
        .find(|(_, _, _, kind)| kind == "helper")
        .cloned();
    match &helper {
        Some((hid, hname, himg, hkind)) => {
            let insp = docker_inspect_json(hid)?;
            let labels = insp
                .pointer("/Config/Labels")
                .cloned()
                .unwrap_or(Value::Null);
            println!(
                "fact10b: 1. helper running: id={hid} name={hname} image={himg} kind={hkind} labels_home={} labels_kind={} mem={} status={}",
                insp.pointer("/Config/Labels/ai.cua.home")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                insp.pointer("/Config/Labels/ai.cua.kind")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                docker_stats_mem(hid),
                insp.pointer("/State/Status")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            );
            println!("fact10b: 1. helper labels={labels}");
        }
        None => {
            println!("fact10b: 1. helper NOT found after A and B ready; containers={containers:?}")
        }
    }
    let cid_a = docker_container_id(&tag, "pasokon-b0-10a").ok_or("A container not found")?;
    let cid_b = docker_container_id(&tag, "pasokon-b0-10b").ok_or("B container not found")?;
    let ip_a = container_ip(&cid_a).unwrap_or_default();
    let ip_b = container_ip(&cid_b).ok_or("B has no IP")?;
    let hp_a = container_host_port(&cid_a).unwrap_or_default();
    let hp_b = container_host_port(&cid_b).unwrap_or_default();
    println!(
        "fact10b: A cid={cid_a} ip={ip_a} host_port={hp_a}; B cid={cid_b} ip={ip_b} host_port={hp_b}"
    );

    // Step 2: from A, host.docker.internal and B:3211 are blocked.
    let spa = spaces.space(id_a.clone()).await?;
    let raw_a = spa.spacesd()?.inner().clone();
    let raw_b = spaces.space(id_b.clone()).await?.spacesd()?.inner().clone();
    println!("fact10b: 2. probes from A (secure default):");
    let targets = [
        (
            "host.docker.internal:looplistener",
            "host.docker.internal",
            loop_port,
        ),
        (
            "host.docker.internal:anylistener",
            "host.docker.internal",
            any_port,
        ),
        ("space-b:3211", ip_b.as_str(), 3211u16),
    ];
    let res2 = run_probes(&spa, &targets).await?;
    println!("fact10b: 2. summary={res2:?}");

    // Step 3: example.com from A; SDK reachability to A and B on 127.0.0.1 from Mac.
    let ex = spa
        .bash(
            "curl -sS -m 8 -o /dev/null -w 'example_http=%{http_code} time=%{time_total}\\n' https://example.com".into(),
            Some(20_000),
        )
        .await?;
    println!(
        "fact10b: 3. from A https://example.com exit={:?} out={} err={}",
        ex.exit_code,
        ex.stdout.trim(),
        ex.stderr.trim()
    );
    let caps_a = raw_a
        .system()
        .get_capabilities(pb::GetCapabilitiesRequest {})
        .await;
    let caps_b = raw_b
        .system()
        .get_capabilities(pb::GetCapabilitiesRequest {})
        .await;
    println!(
        "fact10b: 3. from Mac SDK on 127.0.0.1 ports: A_port={hp_a} ok={} version={:?}; B_port={hp_b} ok={} version={:?}",
        caps_a.is_ok(),
        caps_a.as_ref().ok().map(|r| r.get_ref().version.clone()),
        caps_b.is_ok(),
        caps_b.as_ref().ok().map(|r| r.get_ref().version.clone()),
    );

    // Step 4: real docker stop A, Spaces::start, repeat probes.
    let stop = sh(&format!("docker stop -t 10 {cid_a}"));
    println!(
        "fact10b: 4. docker stop A exit={} out={} err={}",
        stop.0,
        stop.1.trim(),
        stop.2.trim()
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    let t_start = Instant::now();
    let rep = spaces.start(id_a.clone()).await?;
    let spa2 = spaces.space(id_a.clone()).await?;
    spa2.spacesd()?
        .inner()
        .clone()
        .wait_desktop_ready(Duration::from_secs(120))
        .await?;
    println!(
        "fact10b: 4. Spaces::start A report power={} state={} ready_after={:.2}s",
        rep.power,
        rep.state,
        t_start.elapsed().as_secs_f64()
    );
    let cid_a2 =
        docker_container_id(&tag, "pasokon-b0-10a").ok_or("A container not found after start")?;
    let ip_a2 = container_ip(&cid_a2).unwrap_or_default();
    println!("fact10b: 4. A after real stop/start cid={cid_a2} ip={ip_a2}");
    println!("fact10b: 4. probes from A after real stop/start:");
    let res4 = run_probes(&spa2, &targets).await?;
    println!("fact10b: 4. summary={res4:?}");

    // Step 5: open one host port with the SDK localhost preset.
    let settings = cua_sdk::NetworkSettings {
        preset: "localhost".into(),
        localhost_ports: vec![loop_port],
        all_localhost_ports: false,
        allow: vec![],
        deny: vec![],
        custom_base: "internet".into(),
        widened_by: None,
        via: None,
    };
    let set = spaces
        .set_network(id_a.clone(), settings.clone(), false, false)
        .await;
    match &set {
        Ok(r) => println!(
            "fact10b: 5. Spaces::set_network A with NetworkSettings{{preset:\"localhost\", localhost_ports:[{loop_port}]}} applied={} enforcement={} point={} summary={:?} widenings={:?} note={:?}",
            r.applied,
            r.network.enforcement,
            r.network.point,
            r.network.summary,
            r.network.widenings,
            r.network.note
        ),
        Err(e) => println!("fact10b: 5. Spaces::set_network A ERR {e}"),
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let spa3 = spaces.space(id_a.clone()).await?;
    println!("fact10b: 5. probes from A after set_network localhost port {loop_port}:");
    let res5 = run_probes(&spa3, &targets).await?;
    println!("fact10b: 5. summary={res5:?}");
    if !res5
        .iter()
        .any(|(l, open)| l.contains("looplistener") && *open)
    {
        println!(
            "fact10b: 5. opened port not reachable after set_network; trying real stop/start A"
        );
        let _ = sh(&format!("docker stop -t 10 {cid_a2}"));
        tokio::time::sleep(Duration::from_secs(1)).await;
        let _ = spaces.start(id_a.clone()).await?;
        let spa4 = spaces.space(id_a.clone()).await?;
        spa4.spacesd()?
            .inner()
            .clone()
            .wait_desktop_ready(Duration::from_secs(120))
            .await?;
        let res5b = run_probes(&spa4, &targets).await?;
        println!("fact10b: 5. probes after stop/start={res5b:?}");
    }
    let ex5 = spa3
        .bash(
            "curl -sS -m 8 -o /dev/null -w 'example_http=%{http_code} time=%{time_total}\\n' https://example.com".into(),
            Some(20_000),
        )
        .await?;
    println!(
        "fact10b: 5. from A after localhost preset https://example.com exit={:?} out={} err={}",
        ex5.exit_code,
        ex5.stdout.trim(),
        ex5.stderr.trim()
    );

    // Step 6: delete both Spaces, confirm + remove helper, create one new Space,
    // check helper returned and host.docker.internal blocked again.
    delete_space(&spaces, &id_a).await;
    delete_space(&spaces, &id_b).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let after_delete = containers_with_label(&tag);
    println!("fact10b: 6. containers with our home label after deleting A and B={after_delete:?}");
    if let Some((hid, hname, himg, hkind)) = after_delete
        .iter()
        .find(|(_, _, _, k)| k == "helper")
        .cloned()
    {
        let insp = docker_inspect_json(&hid)?;
        let lh = insp
            .pointer("/Config/Labels/ai.cua.home")
            .and_then(Value::as_str)
            .unwrap_or("");
        let lk = insp
            .pointer("/Config/Labels/ai.cua.kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        println!(
            "fact10b: 6. confirming helper ours: id={hid} name={hname} image={himg} kind={hkind} ai.cua.home={lh} ai.cua.kind={lk} match_home={} match_kind={}",
            lh == tag,
            lk == "helper"
        );
        if lh == tag && lk == "helper" {
            let rm = sh(&format!("docker rm -f {hid}"));
            println!(
                "fact10b: 6. removed helper exit={} out={} err={}",
                rm.0,
                rm.1.trim(),
                rm.2.trim()
            );
        } else {
            println!("fact10b: 6. NOT removing container: labels did not match");
        }
    } else {
        println!("fact10b: 6. no helper found to remove");
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    println!(
        "fact10b: 6. containers with our home label after helper removal={:?}",
        containers_with_label(&tag)
    );
    let (id_d, info_d, ready_d) = ready_time(&spaces, "pasokon-b0-10d").await?;
    println!(
        "fact10b: 6. new Space D={} ready_in={ready_d:.2}s power={}",
        info_d.name, info_d.power_state
    );
    let containers_d = containers_with_label(&tag);
    let helper_d = containers_d
        .iter()
        .find(|(_, _, _, k)| k == "helper")
        .cloned();
    match &helper_d {
        Some((hid, hname, himg, hkind)) => println!(
            "fact10b: 6. helper came back: id={hid} name={hname} image={himg} kind={hkind} mem={}",
            docker_stats_mem(hid)
        ),
        None => println!("fact10b: 6. helper did NOT come back; containers={containers_d:?}"),
    }
    let spd = spaces.space(id_d.clone()).await?;
    println!("fact10b: 6. probes from new Space D (host listeners):");
    let res6 = run_probes(
        &spd,
        &[
            (
                "host.docker.internal:looplistener",
                "host.docker.internal",
                loop_port,
            ),
            (
                "host.docker.internal:anylistener",
                "host.docker.internal",
                any_port,
            ),
        ],
    )
    .await?;
    println!("fact10b: 6. summary={res6:?}");

    // Step 7: delete D, remove helper, check no labelled containers/networks left;
    // leave the helper image and record its size.
    delete_space(&spaces, &id_d).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let after_d = containers_with_label(&tag);
    println!("fact10b: 7. containers with our home label after deleting D={after_d:?}");
    if let Some((hid, _, _, _)) = after_d.iter().find(|(_, _, _, k)| k == "helper").cloned() {
        let insp = docker_inspect_json(&hid)?;
        let lh = insp
            .pointer("/Config/Labels/ai.cua.home")
            .and_then(Value::as_str)
            .unwrap_or("");
        let lk = insp
            .pointer("/Config/Labels/ai.cua.kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        println!("fact10b: 7. helper labels ai.cua.home={lh} ai.cua.kind={lk}");
        if lh == tag && lk == "helper" {
            let rm = sh(&format!("docker rm -f {hid}"));
            println!(
                "fact10b: 7. removed helper exit={} out={}",
                rm.0,
                rm.1.trim()
            );
        }
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let left_containers = containers_with_label(&tag);
    let left_nets = labeled_networks(&tag);
    let (_, cua_net_names, _) =
        sh("docker network ls --format '{{.Name}}' | grep '^cua-t-' || true");
    let left_cua_nets: Vec<&str> = cua_net_names
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    println!(
        "fact10b: 7. left containers_with_home={left_containers:?} networks_with_home={left_nets:?} cua_t_networks={left_cua_nets:?}"
    );
    let img = sh("docker image inspect cua-vmm/helper:2 --format '{{.Id}} {{.Size}}'");
    println!(
        "fact10b: 7. helper image left in place: exit={} out={} err={}",
        img.0,
        img.1.trim(),
        img.2.trim()
    );
    let _ = &helper;
    Ok(())
}
