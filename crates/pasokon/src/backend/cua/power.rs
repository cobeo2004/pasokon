//! Starting, pausing, stopping, deleting and connecting to Docker Spaces.

use std::time::Duration;

use bollard::Docker;
use bollard::query_parameters::{RemoveContainerOptions, StopContainerOptions};
use cua_sdk::{Cua, CuaError};
use cua_spacesd_client::SpacesdClient;
use pasokon_core::{CoreError, ErrorCode, Power, SpaceId};
use tokio::time::Instant;

use super::engine;
use super::errors::{from_cua, from_docker, is_not_found};
use super::list;
use super::owned::{self, FullId};
use super::ready::{self, Decision};

pub(crate) const WAIT_READY_SECS: u64 = 120;
const STOP_LIMIT_SECS: i32 = 10;
const OPEN_RETRY: Duration = Duration::from_millis(250);

pub(crate) fn ready_deadline() -> Instant {
    Instant::now() + Duration::from_secs(WAIT_READY_SECS)
}

pub(crate) async fn start(cua: &Cua, home_tag: &str, id: SpaceId) -> Result<(), CoreError> {
    let deadline = ready_deadline();
    let docker = engine::connect().await?;
    let (full_id, power) = locate(&docker, home_tag, id).await?;
    if power == Power::Stopped {
        super::network::close(cua, id, power).await?;
    }
    wait_desktop(cua, &docker, &full_id, id, deadline).await
}

pub(crate) async fn wait_desktop(
    cua: &Cua,
    docker: &Docker,
    full_id: &FullId,
    id: SpaceId,
    deadline: Instant,
) -> Result<(), CoreError> {
    let mut repaired = false;
    loop {
        let client = open_ready_client(cua, id, deadline).await?;
        let left = ready::time_left(deadline, Instant::now());
        let result = ready::wait_ready(&client, left).await;
        let left = ready::time_left(deadline, Instant::now());
        match ready::decide(result, repaired, left) {
            Decision::Ready => return Ok(()),
            Decision::Fail => return Err(ready::not_ready()),
            Decision::Repair => {
                repaired = true;
                // A desktop that answered is running; stop it and let the next
                // pass's Cua start learn the new port.
                stop_container(docker, full_id, Power::Running).await?;
            }
        }
    }
}

async fn open_ready_client(
    cua: &Cua,
    id: SpaceId,
    deadline: Instant,
) -> Result<SpacesdClient, CoreError> {
    let name = id.container_name();
    loop {
        // Cua leaves a running Space as it is, but learns its current port.
        cua.spaces()
            .start(name.clone())
            .await
            .map_err(|error| from_cua(&error))?;
        match try_open_client(cua, id).await {
            Ok(client) => return Ok(client),
            Err(error) if transient(&error) => {
                let left = ready::time_left(deadline, Instant::now());
                if left.is_zero() {
                    return Err(ready::not_ready());
                }
                tokio::time::sleep(OPEN_RETRY.min(left)).await;
            }
            Err(error) => return Err(from_cua(&error)),
        }
    }
}

pub(crate) async fn pause(cua: &Cua, home_tag: &str, id: SpaceId) -> Result<(), CoreError> {
    let docker = engine::connect().await?;
    let (_, power) = locate(&docker, home_tag, id).await?;
    match power {
        Power::Paused => Ok(()),
        Power::Stopped => Err(space_not_running()),
        Power::Running => cua
            .spaces()
            .suspend(id.container_name())
            .await
            .map(|_| ())
            .map_err(|error| from_cua(&error)),
    }
}

pub(crate) async fn stop(home_tag: &str, id: SpaceId) -> Result<(), CoreError> {
    let docker = engine::connect().await?;
    let (full_id, power) = locate(&docker, home_tag, id).await?;
    stop_container(&docker, &full_id, power).await
}

async fn stop_container(docker: &Docker, full_id: &FullId, power: Power) -> Result<(), CoreError> {
    if power == Power::Stopped {
        return Ok(());
    }
    // Cua's Spaces::stop only pauses a container and frees no memory, so stop
    // the container with our own Docker client after the ownership check.
    let was_paused = power == Power::Paused;
    if was_paused {
        docker
            .unpause_container(full_id)
            .await
            .map_err(|error| from_docker(&error))?;
    }
    let options = StopContainerOptions {
        signal: None,
        t: Some(STOP_LIMIT_SECS),
    };
    if let Err(error) = docker.stop_container(full_id, Some(options)).await {
        if was_paused {
            let _ = docker.pause_container(full_id).await;
        }
        return Err(from_docker(&error));
    }
    let inspected = docker
        .inspect_container(full_id, None)
        .await
        .map_err(|error| from_docker(&error))?;
    let state = inspected
        .state
        .and_then(|state| state.status)
        .map_or_else(String::new, |status| status.to_string());
    if owned::map_power(&state) != Some(Power::Stopped) {
        return Err(CoreError::new(
            ErrorCode::BackendFailed,
            "The desktop could not be stopped.",
        ));
    }
    Ok(())
}

pub(crate) async fn delete(cua: &Cua, home_tag: &str, id: SpaceId) -> Result<(), CoreError> {
    let docker = engine::connect().await?;
    let rows = list::fetch_our_rows(&docker, home_tag).await?;
    let name = id.container_name();
    let full_id = owned::find_one(&rows, &name, home_tag)?;
    let spaces = cua.spaces();
    let mut registry_missing = false;
    match spaces.delete(name.clone()).await {
        Ok(_) => {}
        Err(CuaError::NotFound(_)) => registry_missing = true,
        Err(error) => return Err(from_cua(&error)),
    }
    if registry_missing {
        let options = RemoveContainerOptions {
            v: true,
            force: true,
            link: false,
        };
        match docker.remove_container(&full_id, Some(options)).await {
            Ok(()) => {}
            Err(error) if is_not_found(&error) => {}
            Err(error) => return Err(from_docker(&error)),
        }
    }
    let after = list::fetch_our_rows(&docker, home_tag).await?;
    match owned::find_one(&after, &name, home_tag) {
        Err(error) if error.code == ErrorCode::SpaceNotFound => Ok(()),
        _ => Err(CoreError::new(
            ErrorCode::BackendFailed,
            "The desktop could not be deleted.",
        )),
    }
}

pub(crate) async fn connect(
    cua: &Cua,
    home_tag: &str,
    id: SpaceId,
) -> Result<SpacesdClient, CoreError> {
    let docker = engine::connect().await?;
    let (_, power) = locate(&docker, home_tag, id).await?;
    if power != Power::Running {
        return Err(space_not_running());
    }
    open_client(cua, id).await
}

pub(crate) async fn open_client(cua: &Cua, id: SpaceId) -> Result<SpacesdClient, CoreError> {
    try_open_client(cua, id)
        .await
        .map_err(|error| from_cua(&error))
}

async fn try_open_client(cua: &Cua, id: SpaceId) -> Result<SpacesdClient, CuaError> {
    let spaces = cua.spaces();
    let space = spaces.space(id.container_name()).await?;
    let spacesd = space.spacesd()?;
    Ok(spacesd.inner().clone())
}

fn transient(error: &CuaError) -> bool {
    matches!(
        error,
        CuaError::SpacesdNotAvailable(_) | CuaError::Transport(_) | CuaError::Timeout(_)
    )
}

pub(crate) async fn locate(
    docker: &Docker,
    home_tag: &str,
    id: SpaceId,
) -> Result<(FullId, Power), CoreError> {
    let rows = list::fetch_our_rows(docker, home_tag).await?;
    let name = id.container_name();
    let full_id = owned::find_one(&rows, &name, home_tag)?;
    let row = rows
        .iter()
        .find(|row| row.id == full_id)
        .ok_or_else(space_not_found)?;
    let power = match owned::map_power(&row.state) {
        Some(power) => power,
        None => {
            return Err(CoreError::new(
                ErrorCode::BackendFailed,
                "The desktop is in an unknown state.",
            ));
        }
    };
    Ok((full_id, power))
}

fn space_not_found() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")
}

pub(crate) fn space_not_running() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotRunning, "The space is not running.")
}
