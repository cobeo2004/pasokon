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

fn containers_with_home(home_tag: &str) -> Vec<(String, String, String, String)> {
    let Ok(rows) = list_container_rows() else {
        return Vec::new();
    };
    rows.into_iter()
        .filter(|row| row.home == home_tag)
        .map(|row| (row.id, row.name, row.kind, row.home))
        .collect()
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
    let info = create_space(spaces, name, HashMap::new()).await?;
    let id = info.id.clone();
    let space = spaces.space(id.clone()).await?;
    let raw = space.spacesd()?.inner().clone();
    raw.wait_desktop_ready(Duration::from_secs(180)).await?;
    let elapsed = t.elapsed().as_secs_f64();
    Ok((id, space.info(), elapsed))
}

fn print_helper_row(prefix: &str, row: &ContainerRow) -> Result<(), Box<dyn std::error::Error>> {
    let insp = docker_inspect_json(&row.id)?;
    println!(
        "{prefix}: id={} name={} image={} kind={} created_by_home_label={} mem={} status={}",
        row.id,
        row.name,
        insp.pointer("/Config/Image")
            .and_then(Value::as_str)
            .unwrap_or(""),
        row.kind,
        insp.pointer("/Config/Labels/ai.cua.home")
            .and_then(Value::as_str)
            .unwrap_or(""),
        docker_stats_mem(&row.id),
        insp.pointer("/State/Status")
            .and_then(Value::as_str)
            .unwrap_or("")
    );
    Ok(())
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

    let mut made: Vec<String> = Vec::new();
    let result: Result<(), Box<dyn std::error::Error>> = async {
        // Step 1: two Spaces A and B with default secure network settings.
        let (id_a, info_a, ready_a) = ready_time(&spaces, "pasokon-b0-10a").await?;
        made.push(id_a.clone());
        let (id_b, info_b, ready_b) = ready_time(&spaces, "pasokon-b0-10b").await?;
        made.push(id_b.clone());
        println!(
            "fact10b: 1. both ready: A={} ready_in={ready_a:.2}s power={} B={} ready_in={ready_b:.2}s power={}",
            info_a.name, info_a.power_state, info_b.name, info_b.power_state
        );
        match find_helper_row()? {
            Some(helper) => print_helper_row("fact10b: 1. helper running", &helper)?,
            None => println!("fact10b: 1. helper NOT found after A and B ready"),
        }
        let cid_a = find_space_container(&tag, "pasokon-b0-10a")?;
        let cid_b = find_space_container(&tag, "pasokon-b0-10b")?;
        let ip_a = container_ip(&cid_a).ok_or("A has no IP")?;
        let ip_b = container_ip(&cid_b).ok_or("B has no IP")?;
        println!("fact10b: A cid={cid_a} ip={ip_a}; B cid={cid_b} ip={ip_b}");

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

        // Step 3: example.com from A; SDK reachability from the Mac.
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
            "fact10b: 3. from Mac SDK on 127.0.0.1 ports: A ok={} version={:?}; B ok={} version={:?}",
            caps_a.is_ok(),
            caps_a.as_ref().ok().map(|r| r.get_ref().version.clone()),
            caps_b.is_ok(),
            caps_b.as_ref().ok().map(|r| r.get_ref().version.clone()),
        );

        // Step 4: real docker stop A (checked lookup above), Spaces::start.
        let stop = sh(&format!("docker stop -t 10 {cid_a}"));
        if stop.0 != 0 {
            return Err(format!("docker stop A failed: {}", stop.2.trim()).into());
        }
        println!(
            "fact10b: 4. docker stop A exit={} out={}",
            stop.0,
            stop.1.trim()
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
        let cid_a2 = find_space_container(&tag, "pasokon-b0-10a")?;
        let ip_a2 = container_ip(&cid_a2).ok_or("A has no IP after start")?;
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
            .await?;
        println!(
            "fact10b: 5. Spaces::set_network A with NetworkSettings{{preset:\"localhost\", localhost_ports:[{loop_port}]}} applied={} enforcement={} point={} summary={:?} widenings={:?} note={:?}",
            set.applied,
            set.network.enforcement,
            set.network.point,
            set.network.summary,
            set.network.widenings,
            set.network.note
        );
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
            let stop2 = sh(&format!("docker stop -t 10 {cid_a2}"));
            if stop2.0 != 0 {
                return Err(format!("docker stop A retry failed: {}", stop2.2.trim()).into());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            spaces.start(id_a.clone()).await?;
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

        // Step 6: delete A and B, remove the shared helper only if unused,
        // create new Space D, check helper returns and host is blocked again.
        delete_space(&spaces, &id_a).await;
        made.retain(|id| id != &id_a);
        delete_space(&spaces, &id_b).await;
        made.retain(|id| id != &id_b);
        tokio::time::sleep(Duration::from_millis(500)).await;
        println!(
            "fact10b: 6. containers with our home label after deleting A and B={:?}",
            containers_with_home(&tag)
        );
        if let Some(helper) = find_helper_row()? {
            println!(
                "fact10b: 6. helper found by exact name cua-runsc-helper + ai.cua.kind=helper (whatever its home label): id={} kind={} created_by_home_label={}",
                helper.id, helper.kind, helper.home
            );
        } else {
            println!("fact10b: 6. no helper found after deleting A and B");
        }
        let removed = remove_helper_if_unused()?;
        println!("fact10b: 6. remove_helper_if_unused removed={removed}");
        tokio::time::sleep(Duration::from_millis(500)).await;
        println!(
            "fact10b: 6. containers with our home label after helper removal={:?}",
            containers_with_home(&tag)
        );
        let (id_d, info_d, ready_d) = ready_time(&spaces, "pasokon-b0-10d").await?;
        made.push(id_d.clone());
        println!(
            "fact10b: 6. new Space D={} ready_in={ready_d:.2}s power={}",
            info_d.name, info_d.power_state
        );
        match find_helper_row()? {
            Some(helper) => print_helper_row("fact10b: 6. helper came back", &helper)?,
            None => println!("fact10b: 6. helper did NOT come back"),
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

        // Step 7: delete D, remove helper if unused, check leftovers; leave image.
        delete_space(&spaces, &id_d).await;
        made.retain(|id| id != &id_d);
        tokio::time::sleep(Duration::from_millis(500)).await;
        println!(
            "fact10b: 7. containers with our home label after deleting D={:?}",
            containers_with_home(&tag)
        );
        if let Some(helper) = find_helper_row()? {
            println!(
                "fact10b: 7. helper labels ai.cua.home={} ai.cua.kind={}",
                helper.home, helper.kind
            );
        }
        let removed = remove_helper_if_unused()?;
        println!("fact10b: 7. remove_helper_if_unused removed={removed}");
        tokio::time::sleep(Duration::from_millis(500)).await;
        let left_containers = containers_with_home(&tag);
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
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;

    // Always clean up every Space made so far, then the unused helper.
    let mut first = result.err();
    for id in &made {
        delete_space(&spaces, id).await;
    }
    if let Err(error) = remove_helper_if_unused() {
        eprintln!("fact10b: remove_helper_if_unused failed: {error}");
        if first.is_none() {
            first = Some(error.into());
        }
    }
    match first {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
