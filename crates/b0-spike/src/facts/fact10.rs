use std::collections::HashMap;
use std::time::Duration;

use crate::common::*;

fn trim(s: &str, n: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= n {
        s
    } else {
        s.chars().take(n).collect::<String>() + "..."
    }
}

fn labeled_containers(home_tag: &str) -> Vec<(String, String, String)> {
    let (_, out, _) = sh(&format!(
        "docker ps -a --filter label=ai.cua.home={home_tag} --format '{{{{.ID}}}}\t{{{{.Names}}}}\t{{{{.Image}}}}'"
    ));
    out.lines()
        .filter_map(|l| {
            let mut p = l.split('\t');
            Some((
                p.next()?.to_string(),
                p.next()?.to_string(),
                p.next().unwrap_or("").to_string(),
            ))
        })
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

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    for name in ["pasokon-b0-10a", "pasokon-b0-10b"] {
        if let Some(old) = find_space(&spaces, name).await {
            delete_space(&spaces, &old.id).await;
        }
    }
    let home = std::env::var("CUA_HOME")?;
    let tag = host_tag(&home);
    println!(
        "fact10: CUA_HOME={home} home_tag={tag} CUA_SECURE_DEFAULT={}",
        std::env::var("CUA_SECURE_DEFAULT").unwrap_or_else(|_| "unset".into())
    );

    // Host-side TCP listener for the host.docker.internal reachability probe.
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
    println!("fact10: host listeners on 127.0.0.1:{loop_port} and 0.0.0.0:{any_port}");

    let mut made: Vec<String> = Vec::new();
    let result: Result<(), Box<dyn std::error::Error>> = async {
        // Start Space A and check the helper did not come back.
        let a = create_space(&spaces, "pasokon-b0-10a", HashMap::new()).await?;
        let id_a = a.id.clone();
        made.push(id_a.clone());
        let spa = spaces.space(id_a.clone()).await?;
        let raw_a = spa.spacesd()?.inner().clone();
        raw_a.wait_desktop_ready(Duration::from_secs(120)).await?;
        let after_a = labeled_containers(&tag);
        let helper_after_a = find_helper_row()?.is_some();
        let nets_after_a = labeled_networks(&tag);
        println!(
            "fact10: after first Space starts: containers_with_our_home={:?} helper_present={helper_after_a} networks_with_our_label={:?}",
            after_a.iter().map(|(id, n, img)| format!("{n}({id},{img})")).collect::<Vec<_>>(),
            nets_after_a.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>()
        );
        if helper_after_a {
            println!("fact10: HELPER CAME BACK; deleting Space and stopping");
            return Ok::<(), Box<dyn std::error::Error>>(());
        }

        // Start Space B (second Space, max two at once).
        let b = create_space(&spaces, "pasokon-b0-10b", HashMap::new()).await?;
        let id_b = b.id.clone();
        made.push(id_b.clone());
        let spb = spaces.space(id_b.clone()).await?;
        let raw_b = spb.spacesd()?.inner().clone();
        raw_b.wait_desktop_ready(Duration::from_secs(120)).await?;
        let cid_b = find_space_container(&tag, "pasokon-b0-10b")?;
        let ip_b = container_ip(&cid_b).ok_or("container B has no IP")?;
        let cid_a = find_space_container(&tag, "pasokon-b0-10a")?;
        let ip_a = container_ip(&cid_a).ok_or("container A has no IP")?;
        println!(
            "fact10: Space A container={cid_a} ip={ip_a}; Space B container={cid_b} ip={ip_b}; helper_present_after_second_space={}",
            find_helper_row()?.is_some()
        );
        println!(
            "fact10: networks with our home label after two Spaces={:?}",
            labeled_networks(&tag).iter().map(|(_, n)| n.clone()).collect::<Vec<_>>()
        );

        // Reachability probes run inside Space A: only host.docker.internal and B_ip:3211.
        let py = format!(
            r#"python3 - <<'PY'
import json, socket
def probe(host, port, label):
    out = {{"target": label, "host": host, "port": port}}
    try:
        out["resolved"] = socket.gethostbyname(host)
    except Exception as e:
        out["resolved"] = None
        out["dns_error"] = str(e)
        try:
            host = out["resolved"] or host
        except Exception:
            pass
    try:
        infos = socket.getaddrinfo(host, port, type=socket.SOCK_STREAM)
        out["addr"] = infos[0][4][0]
        s = socket.create_connection((out["addr"], port), timeout=3)
        s.settimeout(1)
        try:
            data = s.recv(64).decode("utf-8", "replace")
            out["banner"] = data.strip()
        except Exception as e:
            out["banner_error"] = str(e)
        s.close()
        out["tcp_open"] = True
    except Exception as e:
        out["tcp_open"] = False
        out["error"] = str(e)
    print(json.dumps(out, sort_keys=True))
probe("host.docker.internal", {loop_port}, "host.docker.internal:127listener")
probe("host.docker.internal", {any_port}, "host.docker.internal:anylistener")
probe("{ip_b}", 3211, "space-b:3211")
PY"#
        );
        let out = spa.bash(format!("getent hosts host.docker.internal || true\n{py}"), Some(20_000)).await?;
        println!("fact10: inside Space A probe exit={:?}", out.exit_code);
        for line in out.stdout.lines() {
            if !line.trim().is_empty() {
                println!("fact10: probe: {}", trim(line, 400));
            }
        }
        if !out.stderr.trim().is_empty() {
            println!("fact10: probe stderr: {}", trim(&out.stderr, 400));
        }

        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    let mut first = result.err();
    for id in &made {
        delete_space(&spaces, id).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    if let Err(error) = remove_helper_if_unused() {
        eprintln!("fact10: remove_helper_if_unused failed: {error}");
        if first.is_none() {
            first = Some(error.into());
        }
    }
    let after_all = labeled_containers(&tag);
    let nets_all = labeled_networks(&tag);
    println!(
        "fact10: after deleting both Spaces: containers_with_our_home={:?} networks_with_our_label={:?}",
        after_all
            .iter()
            .map(|(_, n, _)| n.clone())
            .collect::<Vec<_>>(),
        nets_all.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>()
    );
    match first {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
