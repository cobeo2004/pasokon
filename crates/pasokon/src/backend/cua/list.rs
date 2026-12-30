//! Listing the pasokon containers on Docker.

use std::collections::HashMap;

use bollard::Docker;
use bollard::models::ContainerSummary;
use futures_util::stream::{self, StreamExt};
use pasokon_core::{CoreError, ErrorCode, Runtime};

use super::engine;
use super::errors::{self, InspectFailure, from_docker};
use super::memory;
use super::owned::{self, ContainerRow};
use crate::backend::types::SpaceRuntime;

const MAX_INSPECTS: usize = 8;

pub(crate) async fn fetch_all_rows(docker: &Docker) -> Result<Vec<ContainerRow>, CoreError> {
    let options = bollard::query_parameters::ListContainersOptions {
        all: true,
        limit: None,
        size: false,
        filters: None,
    };
    let summaries = docker
        .list_containers(Some(options))
        .await
        .map_err(|error| from_docker(&error))?;
    let mut rows = Vec::with_capacity(summaries.len());
    for summary in summaries {
        rows.push(row_from_summary(&summary)?);
    }
    Ok(rows)
}

pub(crate) async fn fetch_our_rows(
    docker: &Docker,
    home_tag: &str,
) -> Result<Vec<ContainerRow>, CoreError> {
    let mut filters = HashMap::new();
    filters.insert(
        "label".to_string(),
        vec![
            format!("{}={}", cua_vmm::container::LABEL_HOME, home_tag),
            format!("{}={}", cua_vmm::container::LABEL_KIND, "sandbox"),
        ],
    );
    let options = bollard::query_parameters::ListContainersOptions {
        all: true,
        limit: None,
        size: false,
        filters: Some(filters),
    };
    let summaries = docker
        .list_containers(Some(options))
        .await
        .map_err(|error| from_docker(&error))?;
    let mut rows = Vec::new();
    for summary in summaries {
        let row = row_from_summary(&summary)?;
        if owned::is_ours(&row.labels, home_tag) {
            rows.push(row);
        }
    }
    Ok(rows)
}

fn row_from_summary(summary: &ContainerSummary) -> Result<ContainerRow, CoreError> {
    let id = match &summary.id {
        Some(id) if !id.is_empty() => id.clone(),
        _ => {
            return Err(CoreError::new(
                ErrorCode::BackendFailed,
                "Docker returned an incomplete container.",
            ));
        }
    };
    let name = match summary.names.as_ref().and_then(|names| names.first()) {
        Some(value) => value.clone(),
        None => String::new(),
    };
    let labels = match &summary.labels {
        Some(value) => value.clone(),
        None => HashMap::new(),
    };
    let state = summary
        .state
        .map_or_else(String::new, |value| value.to_string());
    let created_at = summary
        .created
        .and_then(|seconds| u64::try_from(seconds).ok())
        .map(|seconds| seconds.saturating_mul(1000));
    Ok(ContainerRow {
        id,
        name,
        labels,
        state,
        created_at,
    })
}

pub(crate) async fn list(home_tag: &str) -> Result<Vec<SpaceRuntime>, CoreError> {
    let docker = engine::connect().await?;
    let rows = fetch_our_rows(&docker, home_tag).await?;
    let info = docker.info().await.map_err(|error| from_docker(&error))?;
    let total_mb = info
        .mem_total
        .and_then(|bytes| u64::try_from(bytes).ok())
        .map_or(0, memory::total_mb);
    let tasks = rows.into_iter().map(|row| {
        let docker_ref = &docker;
        async move {
            let inspected = match docker_ref.inspect_container(&row.id, None).await {
                Ok(value) => value,
                Err(error) => match errors::inspect_failure(&error) {
                    InspectFailure::Skip => return Ok(None),
                    InspectFailure::Fail => return Err(from_docker(&error)),
                },
            };
            let state = inspected
                .state
                .and_then(|state| state.status)
                .map_or_else(String::new, |status| status.to_string());
            let power = match owned::map_power(&state) {
                Some(power) => power,
                None => return Ok(None),
            };
            let memory_bytes = inspected
                .host_config
                .and_then(|config| config.memory)
                .map_or(0, |bytes| bytes);
            let memory_mb = memory::space_memory_mb(memory_bytes, total_mb);
            Ok(Some(SpaceRuntime {
                runtime: Runtime {
                    runtime_id: row.id.clone(),
                    name: owned::normalize_name(&row.name).to_string(),
                    power,
                    created_at: row.created_at,
                },
                memory_mb,
            }))
        }
    });
    let results: Vec<Result<Option<SpaceRuntime>, CoreError>> = stream::iter(tasks)
        .buffer_unordered(MAX_INSPECTS)
        .collect()
        .await;
    let mut found = Vec::new();
    for result in results {
        if let Some(space) = result? {
            found.push(space);
        }
    }
    Ok(found)
}
