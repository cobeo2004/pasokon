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
