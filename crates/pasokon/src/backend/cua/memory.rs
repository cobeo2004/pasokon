//! Reading Docker memory totals and use by other containers.

use std::collections::HashMap;
use std::time::Duration;

use bollard::Docker;
use bollard::query_parameters::StatsOptions;
use futures_util::stream::{self, StreamExt};
use pasokon_core::{CoreError, DockerMemory, ErrorCode, SpaceId};

use super::engine;
use super::errors::{from_docker, is_not_found};
use super::list;
use super::owned::{is_ours, map_power, normalize_name};

const MIB: u64 = 1024 * 1024;
const MAX_SAMPLES: usize = 8;
const STATS_TIMEOUT_SECS: u64 = 5;
const SAMPLE_TRIES: usize = 3;

/// Rounds a byte total down to MiB.
pub fn total_mb(mem_total_bytes: u64) -> u64 {
    mem_total_bytes / MIB
}

/// Returns a Space's memory in MB from its Docker limit, or Docker's total when unlimited.
pub fn space_memory_mb(limit_bytes: i64, total_mb: u64) -> u64 {
    if limit_bytes <= 0 {
        total_mb
    } else {
        (limit_bytes as u64).div_ceil(MIB)
    }
}

/// Returns a listed Space's memory, refusing an unlimited Space when Docker has no total.
pub fn list_space_memory_mb(limit_bytes: i64, total_mb: Option<u64>) -> Result<u64, CoreError> {
    if limit_bytes <= 0 {
        total_mb.ok_or_else(|| {
            CoreError::new(
                ErrorCode::BackendFailed,
                "Docker did not report its total memory.",
            )
        })
    } else {
        Ok(space_memory_mb(limit_bytes, 0))
    }
}

/// Returns a container's memory use in bytes, subtracting inactive file cache.
pub fn usage_bytes(usage: u64, inactive_file: Option<u64>) -> u64 {
    usage.saturating_sub(inactive_file.map_or(0, |bytes| bytes))
}

/// Sums memory samples in bytes and rounds the total up to MiB.
pub fn sum_mb_up(samples: &[u64]) -> u64 {
    let sum = samples
        .iter()
        .fold(0u64, |acc, bytes| acc.saturating_add(*bytes));
    sum.div_ceil(MIB)
}

/// Returns whether a container counts as memory used by others.
pub fn counts_for_others(
    state: &str,
    name: &str,
    labels: &HashMap<String, String>,
    home_tag: &str,
) -> bool {
    if matches!(state, "created" | "exited" | "dead") {
        return false;
    }
    let pasokon_name = SpaceId::from_container_name(normalize_name(name)).is_some();
    // A Space in a state `map_power` does not know (such as `removing`) is
    // left out of `list`, so it must count here or nobody counts its memory.
    !(is_ours(labels, home_tag) && pasokon_name && map_power(state).is_some())
}

/// Returns whether a container still holds memory when Docker sends no usage.
pub fn missing_usage_holds_memory(state: Option<&str>) -> bool {
    state.is_none_or(|state| matches!(state, "running" | "paused"))
}

pub(crate) async fn memory(home_tag: &str) -> Result<DockerMemory, CoreError> {
    let docker = engine::connect().await?;
    let info = docker.info().await.map_err(|error| from_docker(&error))?;
    let total_bytes = info
        .mem_total
        .and_then(|bytes| u64::try_from(bytes).ok())
        .ok_or_else(unreadable)?;
    let rows = list::fetch_all_rows(&docker).await?;
    let ids: Vec<String> = rows
        .into_iter()
        .filter(|row| counts_for_others(&row.state, &row.name, &row.labels, home_tag))
        .map(|row| row.id)
        .collect();
    let tasks = ids.into_iter().map(|id| {
        let docker_ref = &docker;
        async move { sample(docker_ref, &id).await }
    });
    let results: Vec<Result<Option<u64>, CoreError>> = stream::iter(tasks)
        .buffer_unordered(MAX_SAMPLES)
        .collect()
        .await;
    let mut sum = 0u64;
    for result in results {
        if let Some(bytes) = result? {
            sum = sum.saturating_add(bytes);
        }
    }
    Ok(DockerMemory {
        total_mb: total_mb(total_bytes),
        used_by_others_mb: sum_mb_up(&[sum]),
    })
}

/// Samples again when a container restarted between the two looks, within one limit for all tries.
async fn sample(docker: &Docker, id: &str) -> Result<Option<u64>, CoreError> {
    let tries = async {
        for _ in 1..SAMPLE_TRIES {
            if let Ok(found) = sample_once(docker, id).await {
                return Ok(found);
            }
        }
        sample_once(docker, id).await
    };
    tokio::time::timeout(Duration::from_secs(STATS_TIMEOUT_SECS), tries)
        .await
        .unwrap_or_else(|_| Err(unreadable()))
}

async fn sample_once(docker: &Docker, id: &str) -> Result<Option<u64>, CoreError> {
    let options = StatsOptions {
        stream: false,
        one_shot: true,
    };
    let mut stats = docker.stats(id, Some(options));
    match stats.next().await {
        None => Err(unreadable()),
        Some(Err(error)) => {
            if is_not_found(&error) {
                Ok(None)
            } else {
                Err(unreadable())
            }
        }
        Some(Ok(response)) => {
            let memory = response.memory_stats.ok_or_else(unreadable)?;
            let Some(usage) = memory.usage else {
                return if holds_memory(docker, id).await? {
                    Err(unreadable())
                } else {
                    Ok(None)
                };
            };
            let inactive = memory
                .stats
                .as_ref()
                .and_then(|values| values.get("inactive_file"))
                .copied();
            Ok(Some(usage_bytes(usage, inactive)))
        }
    }
}

async fn holds_memory(docker: &Docker, id: &str) -> Result<bool, CoreError> {
    match docker.inspect_container(id, None).await {
        Ok(found) => {
            let state = found.state.and_then(|state| state.status);
            let text = state.map(|status| status.to_string());
            Ok(missing_usage_holds_memory(text.as_deref()))
        }
        Err(error) if is_not_found(&error) => Ok(false),
        Err(_) => Err(unreadable()),
    }
}

fn unreadable() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "Could not read how much memory Docker is using.",
    )
}
