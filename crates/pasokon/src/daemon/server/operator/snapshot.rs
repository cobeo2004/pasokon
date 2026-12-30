//! Reading a snapshot and long-polling for the next change.

use std::time::Duration;

use axum::Json;
use axum::extract::State;

use super::super::body::QueryString;
use super::super::error::ApiError;
use super::super::router::AppState;
use super::super::wire::snapshot::{self, SnapshotResponse};

const MAX_WAIT_MS: u64 = 30_000;

struct SnapshotQuery {
    after: Option<u64>,
    wait_ms: u64,
}

pub(crate) async fn get_snapshot(
    State(state): State<AppState>,
    QueryString(query): QueryString,
) -> Result<Json<SnapshotResponse>, ApiError> {
    let query = parse(query.as_deref())?;
    if let Some(after) = query.after {
        let current = state.hub.version();
        if current == after && query.wait_ms > 0 {
            let deadline = tokio::time::Instant::now() + Duration::from_millis(query.wait_ms);
            tokio::select! {
                _ = state.hub.changed(after) => {}
                _ = tokio::time::sleep_until(deadline) => {}
                _ = state.shutdown.cancelled() => {}
            }
        }
    }
    let version = state.hub.version();
    let snapshot = state.hub.snapshot();
    Ok(Json(snapshot::response(version, &snapshot)))
}

fn parse(query: Option<&str>) -> Result<SnapshotQuery, ApiError> {
    let mut after = None;
    let mut wait_ms = None;
    if let Some(text) = query
        && !text.is_empty()
    {
        for pair in text.split('&') {
            let (key, value) = pair.split_once('=').ok_or_else(ApiError::invalid)?;
            match key {
                "after" => {
                    if after.is_some() {
                        return Err(ApiError::invalid());
                    }
                    let parsed = value.parse::<u64>().map_err(|_| ApiError::invalid())?;
                    after = Some(parsed);
                }
                "waitMs" => {
                    if wait_ms.is_some() {
                        return Err(ApiError::invalid());
                    }
                    let parsed = value.parse::<u64>().map_err(|_| ApiError::invalid())?;
                    if parsed > MAX_WAIT_MS {
                        return Err(ApiError::invalid());
                    }
                    wait_ms = Some(parsed);
                }
                _ => return Err(ApiError::invalid()),
            }
        }
    }
    Ok(SnapshotQuery {
        after,
        wait_ms: wait_ms.unwrap_or_default(),
    })
}
