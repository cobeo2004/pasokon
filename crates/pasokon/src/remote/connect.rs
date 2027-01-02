//! Opening a client to a remote computer and checking its desktop.

use cua_spacesd_client::{ConnectOptions, Endpoint, SpacesdClient, pb};
use pasokon_core::Guest;

use super::limits;
use super::token::RemoteToken;
use super::trouble::Trouble;

/// Connects to a remote computer with its fixed short limits.
pub async fn connect(endpoint: &Endpoint, token: &RemoteToken) -> Result<SpacesdClient, Trouble> {
    let mut options = ConnectOptions::new(endpoint.clone()).token(token.expose());
    options.connect_timeout = limits::connect_timeout();
    options.probe_timeout = limits::probe_timeout();
    SpacesdClient::connect(options)
        .await
        .map_err(|error| Trouble::from_cua(&error))
}

/// Connects, reads the guest OS and waits for its desktop, all within one limit.
pub async fn check_new(
    endpoint: &Endpoint,
    token: &RemoteToken,
) -> Result<(Guest, SpacesdClient), Trouble> {
    let check = async {
        let client = connect(endpoint, token).await?;
        let capabilities = client
            .capabilities()
            .await
            .map_err(|error| Trouble::from_cua(&error))?;
        let guest = guest_of(capabilities.os.as_ref()).ok_or(Trouble::NoDesktop)?;
        client
            .wait_desktop_ready(limits::desktop_wait())
            .await
            .map_err(|error| Trouble::from_cua(&error))?;
        Ok((guest, client))
    };
    match tokio::time::timeout(limits::new_limit(), check).await {
        Ok(result) => result,
        Err(_) => Err(Trouble::NotAnswering),
    }
}

fn guest_of(os: Option<&pb::OperatingSystem>) -> Option<Guest> {
    match pb::OsFamily::try_from(os?.family).ok()? {
        pb::OsFamily::Linux => Some(Guest::Linux),
        pb::OsFamily::Macos => Some(Guest::Macos),
        pb::OsFamily::Windows => Some(Guest::Windows),
        pb::OsFamily::Unspecified => None,
    }
}
