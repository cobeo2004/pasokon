//! Checks the running pasokon service.

use std::time::Duration;

use serde_json::json;

use super::checks::Check;
use crate::client::{self, DaemonClient, Space};

const LIMIT: Duration = Duration::from_secs(5);

pub(super) async fn check() -> Check {
    let info = match client::read_info() {
        Ok(info) => info,
        Err(error) => return Check::failed("service", "pasokon service", error.message),
    };
    if info.version != env!("CARGO_PKG_VERSION") {
        return Check::failed(
            "service",
            "pasokon service",
            "The running service is another version. Restart it in the Pasokon panel in Orca.",
        );
    }
    let lookup = |name: &str| std::env::var(name).ok();
    let agent = client::agent(lookup);
    let daemon = DaemonClient::new(agent, Space::default());
    match daemon.tool("space_list", json!({}), LIMIT).await {
        Ok(_) => Check::ok("service", "pasokon service"),
        Err(error) => Check::failed("service", "pasokon service", error.message),
    }
}
