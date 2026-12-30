use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use bollard::query_parameters::{
    ListContainersOptions, ListNetworksOptions, RemoveContainerOptions,
};
use cua_sdk::{Cua, CuaConfig};
use pasokon::backend::cua::{CuaHome, DockerBackend, connect_docker};

/// The live test environment, with a checked private Cua home.
pub struct LiveEnv {
    pub home: CuaHome,
    pub backend: DockerBackend,
}

pub fn open_cua(home: &CuaHome) -> Arc<Cua> {
    let path = home.home();
    let config = CuaConfig {
        state_dir: Some(path.join("sandboxes").to_string_lossy().into_owned()),
        spaces_home: Some(path.to_string_lossy().into_owned()),
        ..Default::default()
    };
    Cua::embedded(config).expect("open embedded Cua")
}

pub fn live_home() -> CuaHome {
    let raw = std::env::var_os("CUA_HOME").expect(
        "CUA_HOME must be set for live Docker tests; run with H=$(mktemp -d) CUA_HOME=$H ...",
    );
    let user_home = std::env::var_os("HOME").expect("HOME must be set for live Docker tests");
    let home_path = PathBuf::from(raw);
    let checked = CuaHome::check(&home_path, Path::new(&user_home), |name| {
        std::env::var_os(name)
    })
    .unwrap_or_else(|error| {
        panic!(
            "CUA_HOME was refused for live Docker tests: {}",
            error.message
        )
    });
    let resolved_home = std::fs::canonicalize(checked.home())
        .unwrap_or_else(|e| panic!("cannot resolve CUA_HOME: {e}"));
    let temp = std::env::temp_dir();
    let resolved_temp = std::fs::canonicalize(&temp).unwrap_or(temp);
    if resolved_home == resolved_temp || !resolved_home.starts_with(&resolved_temp) {
        panic!(
            "CUA_HOME must be under the temp folder {}; refusing {}",
            resolved_temp.display(),
            resolved_home.display()
        );
    }
    ensure_empty_or_marked(checked.home());
    checked
}

const MARKER: &str = ".pasokon-live-test";

fn ensure_empty_or_marked(home: &Path) {
    let entries: Vec<PathBuf> = match std::fs::read_dir(home) {
        Ok(entries) => entries.flatten().map(|entry| entry.path()).collect(),
        Err(_) => panic!("CUA_HOME must be an empty folder or hold only {MARKER}"),
    };
    if entries.is_empty() {
        std::fs::write(home.join(MARKER), b"pasokon live Docker tests\n")
            .unwrap_or_else(|error| panic!("cannot write {MARKER} in CUA_HOME: {error}"));
        return;
    }
    let marker = home.join(MARKER);
    if std::fs::symlink_metadata(&marker).is_ok_and(|meta| meta.file_type().is_file()) {
        return;
    }
    panic!("CUA_HOME must be empty or hold our {MARKER} marker; refusing to use it");
}

type Snapshot = BTreeMap<PathBuf, (u64, Option<SystemTime>)>;

fn snapshot_dir(root: &Path, dir: &Path, out: &mut Snapshot) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        out.insert(relative, (meta.len(), meta.modified().ok()));
        if meta.is_dir() {
            snapshot_dir(root, &path, out);
        }
    }
}

fn user_cua_snapshot() -> Snapshot {
    let mut out = Snapshot::new();
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return out;
    };
    let root = home.join(".cua");
    if root.exists() {
        snapshot_dir(&root, &root, &mut out);
    }
    out
}

fn filter_for_tag(tag: &str) -> HashMap<String, Vec<String>> {
    let mut filters = HashMap::new();
    filters.insert("label".to_string(), vec![format!("ai.cua.home={tag}")]);
    filters
}

fn summary_name(summary: &bollard::models::ContainerSummary) -> String {
    let raw = summary
        .names
        .as_ref()
        .and_then(|names| names.first())
        .map_or("", |name| name.as_str());
    raw.strip_prefix('/').unwrap_or(raw).to_string()
}

fn summary_kind(summary: &bollard::models::ContainerSummary) -> &str {
    summary
        .labels
        .as_ref()
        .and_then(|labels| labels.get("ai.cua.kind"))
        .map_or("", |kind| kind.as_str())
}

async fn cleanup(home: &CuaHome) -> Result<(), String> {
    let mut problems = Vec::new();
    let cua = open_cua(home);
    let spaces = cua.spaces();
    match spaces.list().await {
        Ok(list) => {
            for space in list {
                let id = space.id;
                let _ = spaces.delete(id.clone()).await;
                let _ = spaces.remove(id).await;
            }
        }
        Err(error) => problems.push(format!("could not list Cua Spaces: {error}")),
    }
    drop(cua);

    let docker = connect_docker()
        .await
        .map_err(|error| format!("could not connect to Docker for cleanup: {}", error.message))?;
    let tag = home.tag();
    let container_filter = filter_for_tag(tag);
    let list_containers = ListContainersOptions {
        all: true,
        limit: None,
        size: false,
        filters: Some(container_filter.clone()),
    };
    let containers = docker
        .list_containers(Some(list_containers.clone()))
        .await
        .map_err(|e| format!("cleanup list containers: {e}"))?;
    for summary in &containers {
        let name = summary_name(summary);
        if name == "cua-runsc-helper" || summary_kind(summary) == "helper" {
            continue;
        }
        if let Some(id) = &summary.id {
            let options = RemoveContainerOptions {
                v: true,
                force: true,
                link: false,
            };
            let _ = docker.remove_container(id, Some(options)).await;
        }
    }

    let list_networks = ListNetworksOptions {
        filters: Some(container_filter),
    };
    let networks = docker
        .list_networks(Some(list_networks.clone()))
        .await
        .map_err(|e| format!("cleanup list networks: {e}"))?;
    for network in &networks {
        if let Some(target) = network.id.clone().or_else(|| network.name.clone()) {
            let _ = docker.remove_network(&target).await;
        }
    }

    let containers_after = docker
        .list_containers(Some(list_containers))
        .await
        .map_err(|e| format!("cleanup re-list containers: {e}"))?;
    for summary in &containers_after {
        let name = summary_name(summary);
        if name != "cua-runsc-helper" {
            problems.push(format!("container left with our home tag: {name}"));
        }
    }
    let networks_after = docker
        .list_networks(Some(list_networks))
        .await
        .map_err(|e| format!("cleanup re-list networks: {e}"))?;
    for network in &networks_after {
        let name = network
            .name
            .clone()
            .unwrap_or_else(|| network.id.clone().unwrap_or_default());
        problems.push(format!("network left with our home tag: {name}"));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; "))
    }
}

/// Runs a live test body in a spawned task, then always cleans up this Cua home.
pub async fn with_live<F, Fut>(body: F)
where
    F: FnOnce(LiveEnv) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let home = live_home();
    let before = user_cua_snapshot();
    let backend = DockerBackend::open(home.clone())
        .unwrap_or_else(|error| panic!("DockerBackend::open failed: {}", error.message));
    let env = LiveEnv {
        home: home.clone(),
        backend,
    };
    let handle = tokio::spawn(async move {
        body(env).await;
    });
    let body_result = handle.await;
    let cleanup_result = cleanup(&home).await;
    let after = user_cua_snapshot();

    if let Err(error) = &cleanup_result {
        eprintln!("live cleanup problem: {error}");
    }
    if before != after {
        eprintln!("~/.cua metadata changed during the live test");
    }

    match body_result {
        Err(join_error) if join_error.is_panic() => {
            std::panic::resume_unwind(join_error.into_panic());
        }
        Err(join_error) => panic!("live test task failed: {join_error}"),
        Ok(()) => {
            if let Err(error) = cleanup_result {
                panic!("live cleanup failed: {error}");
            }
            assert_eq!(after, before, "~/.cua must be unchanged by the live test");
        }
    }
}

pub async fn container_names() -> Vec<String> {
    let docker = connect_docker().await.expect("connect to Docker");
    let options = ListContainersOptions {
        all: true,
        limit: None,
        size: false,
        filters: None,
    };
    docker
        .list_containers(Some(options))
        .await
        .expect("list all containers")
        .iter()
        .map(summary_name)
        .collect()
}
