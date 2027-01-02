//! Opening one Mac localhost port for a Space, and closing it again.

use cua_sdk::{Cua, NetworkSettings};
use pasokon_core::{CoreError, ErrorCode, Power, SpaceId};

use super::engine;
use super::power::{self, locate};

const OPEN_FAILED: &str = "The port could not be opened.";
const CLOSE_FAILED: &str = "The port could not be closed.";

pub(crate) async fn set_host_port(
    cua: &Cua,
    home_tag: &str,
    id: SpaceId,
    port: Option<u16>,
) -> Result<(), CoreError> {
    let docker = engine::connect().await?;
    let (_, power) = locate(&docker, home_tag, id).await?;
    match port {
        Some(port) => {
            if power != Power::Running {
                return Err(power::space_not_running());
            }
            open(cua, id, port).await
        }
        None => close(cua, id, power).await,
    }
}

/// Closes the port. In a container that is up, a setting Cua only saved for
/// the next start leaves the port open, so that is a failure.
pub(crate) async fn close(cua: &Cua, id: SpaceId, power: Power) -> Result<(), CoreError> {
    let result = cua
        .spaces()
        .set_network(
            id.container_name(),
            NetworkSettings::default(),
            false,
            false,
        )
        .await;
    match result {
        Ok(result) if power == Power::Stopped || result.applied == "now" => Ok(()),
        _ => Err(CoreError::new(ErrorCode::BackendFailed, CLOSE_FAILED)),
    }
}

async fn open(cua: &Cua, id: SpaceId, port: u16) -> Result<(), CoreError> {
    let settings = NetworkSettings {
        preset: "localhost".into(),
        localhost_ports: vec![port],
        ..Default::default()
    };
    let result = cua
        .spaces()
        .set_network(id.container_name(), settings, false, false)
        .await;
    let opened = match result {
        Ok(result) => {
            let network = &result.network;
            let returned = &network.settings;
            result.applied == "now"
                && network.enforcement == "enforced"
                && network.note.is_none()
                && returned.preset == "localhost"
                && returned.localhost_ports == [port]
                && !returned.all_localhost_ports
        }
        Err(_) => false,
    };
    if opened {
        return Ok(());
    }
    let _ = close(cua, id, Power::Running).await;
    Err(CoreError::new(ErrorCode::BackendFailed, OPEN_FAILED))
}
