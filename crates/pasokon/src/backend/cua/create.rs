//! Creating a Docker Space through Cua, with progress and failure cleanup.

use std::sync::Arc;

use bollard::models::PortMap;
use cua_sdk::{Cua, SpaceCreateListener, SpaceCreateOptions, SpaceCreateProgress};
use pasokon_core::{CoreError, ErrorCode, Power, Runtime, SpaceId};

use super::{engine, errors, home::CuaHome, list, owned, power};
use crate::backend::types::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceRuntime,
};

/// The pinned Linux desktop image from backend-plan.md section 2.
pub const DESKTOP_IMAGE: &str = "ghcr.io/trycua/linux:24.04@sha256:ba25cc7555f4d8e84f4df46244ff50ed376c83de27bed8eeec04a586af7ade26";

/// Builds the exact Cua create options for a Space, leaving the firewall on.
pub fn space_options(request: &CreateRequest) -> SpaceCreateOptions {
    let name = request.id.container_name();
    SpaceCreateOptions {
        image: Some(DESKTOP_IMAGE.to_string()),
        on: Some("local".to_string()),
        kind: Some("container".to_string()),
        runtime: Some("runc".to_string()),
        name: Some(name.clone()),
        cpus: Some(2),
        memory_mb: Some(request.memory_mb),
        timeout_ms: Some(600_000),
        wait: Some(true),
        reuse: false,
        create_id: Some(name),
        ..Default::default()
    }
}

/// Returns true when Cua has no network note and every published port is loopback.
pub fn network_protected(network_note: Option<&str>, port_bindings: Option<&PortMap>) -> bool {
    if network_note.is_some() {
        return false;
    }
    let Some(bindings) = port_bindings else {
        return true;
    };
    for published in bindings.values() {
        let Some(published) = published else {
            continue;
        };
        for binding in published {
            if binding.host_ip.as_deref() != Some("127.0.0.1") {
                return false;
            }
        }
    }
    true
}

struct Forward {
    sink: ProgressSink,
}

impl SpaceCreateListener for Forward {
    fn on_progress(&self, progress: SpaceCreateProgress) {
        if let Some(mapped) = CreateProgress::from_cua(&progress.phase, progress.fraction)
            && mapped.phase != CreatePhase::Ready
        {
            (self.sink)(mapped);
        }
    }
}

pub(crate) async fn create(
    cua: &Cua,
    home: &CuaHome,
    request: CreateRequest,
    progress: ProgressSink,
) -> Result<SpaceRuntime, CoreError> {
    let space_id = request.id;
    let name = space_id.container_name();
    let docker = engine::connect().await?;
    let existing = list::fetch_all_rows(&docker).await?;
    if existing
        .iter()
        .any(|row| owned::normalize_name(&row.name) == name)
    {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "A Space with this id already exists.",
        ));
    }
    let options = space_options(&request);
    let listener: Arc<dyn SpaceCreateListener> = Arc::new(Forward {
        sink: progress.clone(),
    });
    let created = cua
        .spaces()
        .create_with_progress(options, listener)
        .await
        .map_err(|error| errors::from_cua(&error))?;
    let info = match created.space {
        Some(info) => info,
        None => {
            return Err(CoreError::new(
                ErrorCode::BackendFailed,
                "Cua did not return the new Space.",
            ));
        }
    };
    let network_note = info.network_note.clone();
    let created_at = u64::try_from(info.created_at_unix)
        .ok()
        .filter(|seconds| *seconds > 0)
        .map(|seconds| seconds.saturating_mul(1000));
    let ours = match list::fetch_our_rows(&docker, home.tag()).await {
        Ok(rows) => rows,
        Err(error) => {
            return Err(cleanup_after_failure(cua, home, space_id, error).await);
        }
    };
    let full_id = match owned::find_one(&ours, &name, home.tag()) {
        Ok(id) => id,
        Err(error) => {
            return Err(cleanup_after_failure(cua, home, space_id, error).await);
        }
    };
    let inspected = match docker.inspect_container(&full_id, None).await {
        Ok(value) => value,
        Err(error) => {
            let first = errors::from_docker(&error);
            return Err(cleanup_after_failure(cua, home, space_id, first).await);
        }
    };
    let port_bindings = inspected
        .host_config
        .and_then(|config| config.port_bindings);
    if !network_protected(network_note.as_deref(), port_bindings.as_ref()) {
        let first = CoreError::new(
            ErrorCode::BackendFailed,
            "The desktop started without network protection, so it was removed.",
        );
        return Err(cleanup_after_failure(cua, home, space_id, first).await);
    }
    let ready = async {
        let client = power::open_client(cua, space_id).await?;
        power::wait_ready(&client).await
    }
    .await;
    if let Err(first) = ready {
        return Err(cleanup_after_failure(cua, home, space_id, first).await);
    }
    progress(CreateProgress::new(CreatePhase::Ready, Some(1.0)));
    Ok(SpaceRuntime {
        runtime: Runtime {
            runtime_id: full_id,
            name,
            power: Power::Running,
            created_at,
        },
        memory_mb: request.memory_mb,
    })
}

pub(crate) async fn cancel_create(cua: &Cua, id: SpaceId) -> Result<(), CoreError> {
    cua.spaces()
        .cancel_create(id.container_name())
        .await
        .map(|_| ())
        .map_err(|error| errors::from_cua(&error))
}

async fn cleanup_after_failure(
    cua: &Cua,
    home: &CuaHome,
    id: SpaceId,
    first: CoreError,
) -> CoreError {
    match power::delete(cua, home.tag(), id).await {
        Ok(()) => first,
        Err(error) if error.code == ErrorCode::SpaceNotFound => first,
        Err(_) => CoreError::new(
            first.code,
            format!(
                "{} It could not be removed; it will show as an unknown desktop.",
                first.message
            ),
        ),
    }
}
