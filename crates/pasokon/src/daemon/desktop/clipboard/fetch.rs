//! Copying a Space's clipboard text to the Mac for a person.

use std::sync::Arc;

use pasokon_core::{CoreError, Private, SpaceId};

use super::{HostClipboard, MAX_TEXT_BYTES, too_large};
use crate::daemon::Hub;
use crate::daemon::desktop::Connections;

pub(crate) async fn fetch(
    hub: &Hub,
    connections: &Arc<Connections>,
    clipboard: &HostClipboard,
    space: SpaceId,
) -> Result<u64, CoreError> {
    let epoch = hub.person_epoch(space)?;
    hub.person_input(space, epoch)?;
    let connection = connections.acquire(space).await?;
    let limit = connection.timeouts().request;
    let text = connection
        .request(limit, || connection.client().get_clipboard())
        .await?;
    let Some(text) = text else {
        return Ok(0);
    };
    let text = Private::new(text);
    if text.expose().is_empty() {
        return Ok(0);
    }
    if text.expose().len() > MAX_TEXT_BYTES {
        return Err(too_large());
    }
    let bytes = text.expose().len() as u64;
    hub.person_input(space, epoch)?;
    clipboard.write(&text).await?;
    Ok(bytes)
}
