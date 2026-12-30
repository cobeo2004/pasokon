//! Finding and connecting to the Docker engine Cua uses.

use bollard::API_DEFAULT_VERSION;
use bollard::Docker;
use pasokon_core::{CoreError, ErrorCode};

use super::errors::docker_not_running;

const TIMEOUT_SECS: u64 = 60;

/// Connects to the Docker engine Cua would use, fresh on every call.
pub async fn connect() -> Result<Docker, CoreError> {
    let discovered = tokio::task::spawn_blocking(cua_vmm::container::engine::discover)
        .await
        .map_err(|_| docker_not_running())?;
    let endpoint = discovered.ok_or_else(docker_not_running)?;
    let uri = endpoint.uri;
    let docker = if uri.starts_with("unix://") {
        Docker::connect_with_socket(&uri, TIMEOUT_SECS, API_DEFAULT_VERSION)
    } else if uri.starts_with("tcp://") || uri.starts_with("http://") {
        Docker::connect_with_http(&uri, TIMEOUT_SECS, API_DEFAULT_VERSION)
    } else {
        return Err(CoreError::new(
            ErrorCode::BackendFailed,
            "Docker uses an unsupported connection type.",
        ));
    }
    .map_err(|_| docker_not_running())?;
    docker.ping().await.map_err(|_| docker_not_running())?;
    Ok(docker)
}
