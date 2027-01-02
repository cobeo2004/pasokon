//! Replacing the process once with a clean Cua environment.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use pasokon_core::{CoreError, ErrorCode};

/// Re-executes the executable once with only the daemon's own Cua environment.
pub fn ensure(data_dir: &Path) -> Result<(), CoreError> {
    if std::env::var_os("PASOKON_DAEMON_ENV").as_deref() == Some(OsStr::new("1")) {
        return check_marked_environment();
    }
    let executable = std::env::current_exe().map_err(|_| exec_error())?;
    let mut command = Command::new(executable);
    command.args(std::env::args_os().skip(1));
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"CUA_") {
            command.env_remove(name);
        }
    }
    command.env("CUA_HOME", data_dir.join("cua"));
    command.env("DO_NOT_TRACK", "1");
    command.env("CUA_TELEMETRY", "0");
    command.env("PASOKON_DAEMON_ENV", "1");
    let existing = std::env::var("NO_PROXY")
        .ok()
        .or_else(|| std::env::var("no_proxy").ok());
    command.env("NO_PROXY", no_proxy_with_loopback(existing.as_deref()));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _error = command.exec();
    }
    #[cfg(not(unix))]
    {
        let _ = command;
    }
    Err(exec_error())
}

const LOOPBACK: [&str; 3] = ["127.0.0.1", "localhost", "::1"];

/// Joins an existing NO_PROXY list with the loopback hosts, without repeats.
pub(crate) fn no_proxy_with_loopback(existing: Option<&str>) -> String {
    let Some(existing) = existing else {
        return LOOPBACK.join(",");
    };
    let parts: Vec<&str> = existing
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.contains(&"*") {
        return existing.to_string();
    }
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for part in parts {
        let key = part.to_ascii_lowercase();
        if !seen.contains(&key) {
            seen.push(key);
            out.push(part.to_string());
        }
    }
    for host in LOOPBACK {
        let key = host.to_string();
        if !seen.contains(&key) {
            seen.push(key);
            out.push(host.to_string());
        }
    }
    out.join(",")
}

fn check_marked_environment() -> Result<(), CoreError> {
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"CUA_")
            && name.as_os_str() != OsStr::new("CUA_HOME")
            && name.as_os_str() != OsStr::new("CUA_TELEMETRY")
        {
            return Err(env_error());
        }
    }
    Ok(())
}

fn env_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "Only the daemon may set its CUA environment.",
    )
}

fn exec_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The service could not restart itself.",
    )
}

#[cfg(test)]
mod tests {
    use super::no_proxy_with_loopback;

    #[test]
    fn no_proxy_without_existing_lists_loopback() {
        assert_eq!(no_proxy_with_loopback(None), "127.0.0.1,localhost,::1");
        assert_eq!(no_proxy_with_loopback(Some("")), "127.0.0.1,localhost,::1");
    }

    #[test]
    fn no_proxy_keeps_existing_without_repeats() {
        assert_eq!(
            no_proxy_with_loopback(Some("example.com")),
            "example.com,127.0.0.1,localhost,::1"
        );
        assert_eq!(
            no_proxy_with_loopback(Some("localhost, proxy.local, 127.0.0.1")),
            "localhost,proxy.local,127.0.0.1,::1"
        );
        assert_eq!(
            no_proxy_with_loopback(Some("LOCALHOST,LOCALHOST")),
            "LOCALHOST,127.0.0.1,::1"
        );
    }

    #[test]
    fn no_proxy_keeps_a_star_as_it_is() {
        assert_eq!(no_proxy_with_loopback(Some("*")), "*");
        assert_eq!(
            no_proxy_with_loopback(Some("example.com, *")),
            "example.com, *"
        );
    }
}
