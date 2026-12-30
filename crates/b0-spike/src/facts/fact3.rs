use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;

use crate::common::*;
use crate::facts::maybe_delete;

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let sampler = LsofSampler::start("fact3");
    let result = inner().await;
    sampler.stop("fact3").print();
    result
}

fn home_snapshot() -> (bool, String) {
    let (_, out, _) = sh(
        "if [ -d \"$HOME/.cua\" ]; then find \"$HOME/.cua\" -print0 | xargs -0 stat -f '%N|%z|%m|%Sp' | sort; else echo ABSENT; fi",
    );
    (out.trim() != "ABSENT", out)
}

fn diff_summary(old: &str, new: &str) -> String {
    let old: std::collections::BTreeSet<&str> = old.lines().collect();
    let new: std::collections::BTreeSet<&str> = new.lines().collect();
    let mut out = Vec::new();
    for l in old.difference(&new).take(5) {
        out.push(format!("removed {l}"));
    }
    for l in new.difference(&old).take(5) {
        out.push(format!("added {l}"));
    }
    out.join("; ")
}

async fn inner() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-3").await {
        delete_space(&spaces, &old.id).await;
    }
    let before = home_snapshot();
    println!(
        "fact3: ~/.cua before create: present={} entries={}",
        before.0,
        before.1.lines().count()
    );
    let mut labels = HashMap::new();
    labels.insert(
        "pasokon.b0.label".to_string(),
        "from-space-create-options".to_string(),
    );
    let outcome = create_space(&spaces, "pasokon-b0-3", labels).await?;
    let info = outcome.info.clone();
    let id = info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let raw = space.spacesd()?.inner().clone();
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;
        println!(
            "fact3: space id={} name={} sdk labels={:?}",
            info.id, info.name, info.labels
        );
        let home = std::env::var("CUA_HOME")?;
        let tag = host_tag(&home);
        let cid = docker_container_id(&tag, "pasokon-b0-3").ok_or("no container")?;
        let insp = docker_inspect_json(&cid)?;
        let container_labels = insp
            .pointer("/Config/Labels")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut names: Vec<String> = container_labels.keys().cloned().collect();
        names.sort();
        println!("fact3: container label names ({}): {names:?}", names.len());
        let label_home = container_labels.get("ai.cua.home").and_then(Value::as_str);
        println!(
            "fact3: ai.cua.home={label_home:?} sha256_12={tag} match={}",
            label_home == Some(tag.as_str())
        );
        let given = container_labels
            .get("pasokon.b0.label")
            .and_then(Value::as_str);
        println!("fact3: SpaceCreateOptions label on container pasokon.b0.label={given:?}");
        let meta: Value = serde_json::from_str(&std::fs::read_to_string(
            cua_home().join("space-meta.json"),
        )?)?;
        let meta_labels = meta
            .get(&id)
            .and_then(|v| v.get("labels"))
            .cloned()
            .unwrap_or(Value::Null);
        println!("fact3: same label in CUA_HOME space-meta.json={meta_labels}");
        let mode = sh(&format!(
            "stat -f '%Sp' '{}'",
            cua_home().join("spaces-credentials.json").to_string_lossy()
        ));
        println!("fact3: spaces-credentials.json mode={}", mode.1.trim());
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    let after_create = home_snapshot();
    println!(
        "fact3: ~/.cua after create: present={} entries={} unchanged={}",
        after_create.0,
        after_create.1.lines().count(),
        after_create.1 == before.1
    );
    if after_create.1 != before.1 {
        println!(
            "fact3: ~/.cua diff: {}",
            diff_summary(&before.1, &after_create.1)
        );
    }
    maybe_delete(&spaces, Some(&id)).await;
    let after_delete = home_snapshot();
    println!(
        "fact3: ~/.cua after delete: unchanged_since_start={}",
        after_delete.1 == before.1
    );
    result
}
