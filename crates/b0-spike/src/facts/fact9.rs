use std::collections::BTreeSet;

use serde_json::Value;

use crate::common::cua_home;

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let dir = cua_home().join("lsof");
    let mut entries = Vec::new();
    if dir.is_dir() {
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json")
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("fact"))
            {
                entries.push(path);
            }
        }
    }
    entries.sort();
    let mut total_samples = 0u64;
    let mut total_seconds = 0.0f64;
    let mut min_rate = f64::INFINITY;
    let mut max_rate = 0.0f64;
    let mut remaining = BTreeSet::new();
    for path in &entries {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let tag = v.get("tag").and_then(Value::as_str).unwrap_or("?");
        let samples = v.get("samples").and_then(Value::as_u64).unwrap_or(0);
        let seconds = v.get("seconds").and_then(Value::as_f64).unwrap_or(0.0);
        let rate = v.get("rate").and_then(Value::as_f64).unwrap_or(0.0);
        let remotes: Vec<String> = v
            .get("non_loopback_remotes")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        println!(
            "fact9: {tag}: samples={samples} seconds={seconds:.2} rate={rate:.2}/s non_loopback_remotes={remotes:?}"
        );
        total_samples += samples;
        total_seconds += seconds;
        min_rate = min_rate.min(rate);
        max_rate = max_rate.max(rate);
        for r in remotes {
            remaining.insert(r);
        }
    }
    println!(
        "fact9: total samples={total_samples} over {total_seconds:.2}s; rate range {min_rate:.2}-{max_rate:.2}/s (all runs sampled with lsof -nP -i -a -p <spike pid> every 100ms)"
    );
    println!(
        "fact9: every non-loopback remote address seen in facts 2-5={:?}",
        remaining.into_iter().collect::<Vec<_>>()
    );
    println!(
        "fact9: not visible with this method: UNIX-domain sockets (Docker socket, local Cua sockets), child processes of the spike (lsof was run on the spike PID only), hostnames (lsof -nP prints raw IPs), and connections shorter than the ~100ms sampling interval; also no traffic if it is blocked before a socket is created"
    );
    Ok(())
}
