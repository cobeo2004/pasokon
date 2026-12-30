mod common;
mod facts;
mod proxy;

use std::env;

async fn cleanup() -> Result<(), Box<dyn std::error::Error>> {
    let cua = common::open_cua()?;
    let spaces = cua.spaces();
    for s in spaces.list().await? {
        if s.name.starts_with("pasokon-b0-") {
            println!("cleanup: found {}/{} power={}", s.id, s.name, s.power_state);
            common::delete_space(&spaces, &s.id).await;
        }
    }
    let removed = common::remove_helper_if_unused()?;
    println!("cleanup: remove_helper_if_unused removed={removed}");
    let tag = common::host_tag(&env::var("CUA_HOME")?);
    let (ps_code, containers, ps_err) = common::sh(&format!(
        "docker ps -a --filter label=ai.cua.home={tag} --format '{{{{.ID}}}} {{{{.Names}}}}'"
    ));
    if ps_code != 0 {
        eprintln!(
            "cleanup: docker ps filtered by home failed: {}",
            ps_err.trim()
        );
    } else {
        for line in containers.lines() {
            let mut parts = line.split_whitespace();
            if let (Some(id), Some(name)) = (parts.next(), parts.next()) {
                println!("cleanup: leftover container with our home label: {id} {name}");
            }
        }
    }
    let (net_code, nets, net_err) = common::sh(&format!(
        "docker network ls --filter label=ai.cua.home={tag} --format '{{{{.ID}}}} {{{{.Name}}}}'"
    ));
    if net_code != 0 {
        eprintln!(
            "cleanup: docker network ls filtered by home failed: {}",
            net_err.trim()
        );
    } else {
        for line in nets.lines() {
            let mut parts = line.split_whitespace();
            if let (Some(id), Some(name)) = (parts.next(), parts.next())
                && name.starts_with("cua-t-")
            {
                let (rm_code, _, rm_err) = common::sh(&format!("docker network rm {id}"));
                if rm_code != 0 {
                    eprintln!(
                        "cleanup: docker network rm {name} ({id}) failed: {}",
                        rm_err.trim()
                    );
                } else {
                    println!("cleanup: removed our network {name} ({id})");
                }
            }
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let command = args.first().map(String::as_str);
    if matches!(
        command,
        Some(
            "fact2"
                | "fact3"
                | "fact4"
                | "fact5"
                | "fact6"
                | "fact6b"
                | "fact6c"
                | "fact7"
                | "fact8"
                | "fact9"
                | "fact10"
                | "fact10b"
                | "cleanup"
        )
    ) {
        let _ = common::checked_cua_home();
    }
    let result = match command {
        Some("fact2") => facts::fact2::run().await,
        Some("fact3") => facts::fact3::run().await,
        Some("fact4") => facts::fact4::run().await,
        Some("fact5") => facts::fact5::run().await,
        Some("fact6") => facts::fact6::run().await,
        Some("fact6b") => facts::fact6b::run().await,
        Some("fact6c") => facts::fact6c::run().await,
        Some("fact7") => facts::fact7::run().await,
        Some("fact8") => facts::fact8::run().await,
        Some("fact9") => facts::fact9::run().await,
        Some("fact10") => facts::fact10::run().await,
        Some("fact10b") => facts::fact10b::run().await,
        Some("cleanup") => cleanup().await,
        _ => {
            eprintln!(
                "usage: b0-spike <fact2|fact3|fact4|fact5|fact6|fact6b|fact6c|fact7|fact8|fact9|fact10|fact10b|cleanup>"
            );
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        if let Some(cua_err) = e.downcast_ref::<cua_sdk::CuaError>() {
            eprintln!("cua error: {cua_err}");
        }
        std::process::exit(1);
    }
}
