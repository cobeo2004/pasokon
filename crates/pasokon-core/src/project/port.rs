//! Rules for the one Mac port a Space may open.

use crate::shared::{CoreError, ErrorCode};

/// The lowest port a Space may open on this Mac.
pub const MIN_PORT: u16 = 1024;
/// The highest port a Space may open on this Mac.
pub const MAX_PORT: u16 = 49151;

const RESERVED: [u16; 4] = [2375, 2376, 3211, 6768];
const BLOCKED_COMPONENTS: [&str; 3] = ["orca.app", "docker.app", "orbstack.app"];
const BLOCKED_NAMES: [&str; 10] = [
    "orca",
    "pasokon",
    "sshd",
    "launchd",
    "dockerd",
    "containerd",
    "vpnkit",
    "colima",
    "limactl",
    "docker",
];
const BLOCKED_PREFIXES: [&str; 4] = ["sshd-", "com.docker.", "orca helper", "docker-"];

/// Checks that a person may try to open this Mac port for a Space.
pub fn check_port(port: u16) -> Result<(), CoreError> {
    if !(MIN_PORT..=MAX_PORT).contains(&port) {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "The port must be from 1024 to 49151.",
        ));
    }
    if RESERVED.contains(&port) {
        return Err(CoreError::new(
            ErrorCode::PortBlocked,
            "This port is reserved and can't be opened.",
        ));
    }
    Ok(())
}

/// Returns whether a program full path is one a Space must not reach.
///
/// This stops mistakes by checking the program's name; it does not stop a
/// program that lies about its name.
pub fn blocked_program(path: &str) -> bool {
    if path.is_empty() {
        return true;
    }
    let lower = path.to_ascii_lowercase();
    let components: Vec<&str> = lower.split('/').filter(|part| !part.is_empty()).collect();
    if components
        .iter()
        .any(|part| BLOCKED_COMPONENTS.contains(part))
    {
        return true;
    }
    let last = match components.last() {
        Some(part) => *part,
        None => return true,
    };
    BLOCKED_NAMES.contains(&last)
        || BLOCKED_PREFIXES
            .iter()
            .any(|prefix| last.starts_with(prefix))
}
