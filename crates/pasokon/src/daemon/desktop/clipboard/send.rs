//! Sending the Mac's clipboard text to a Space for a person.

use std::sync::Arc;

use pasokon_core::{CoreError, SpaceId};

use super::HostClipboard;
use crate::daemon::Hub;
use crate::daemon::desktop::Connections;

pub(crate) async fn send(
    hub: &Hub,
    connections: &Arc<Connections>,
    clipboard: &HostClipboard,
    space: SpaceId,
) -> Result<u64, CoreError> {
    let epoch = hub.person_epoch(space)?;
    hub.person_input(space, epoch)?;
    let text = clipboard.read().await?;
    if text.expose().is_empty() {
        return Ok(0);
    }
    let connection = connections.acquire(space).await?;
    let lock = connections.person(space);
    let _person = lock.lock().await;
    hub.person_input(space, epoch)?;
    let bytes = text.expose().len() as u64;
    let value = text.expose();
    let limit = connection.timeouts().request;
    connection
        .request(limit, || connection.client().set_clipboard(value))
        .await?;
    Ok(bytes)
}
