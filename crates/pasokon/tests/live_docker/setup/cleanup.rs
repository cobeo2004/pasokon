use std::collections::HashMap;

use bollard::query_parameters::{
    ListContainersOptions, ListNetworksOptions, RemoveContainerOptions,
};
use pasokon::backend::cua::{CuaHome, connect_docker};

use super::home::open_cua;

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

pub(super) async fn cleanup(home: &CuaHome) -> Result<(), String> {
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
