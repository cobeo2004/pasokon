//! Reading the first line of settings from the parent process on stdin.

use std::io::{BufRead, Read};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use pasokon_core::{CoreError, ErrorCode, Limits};
use serde::Deserialize;

use crate::daemon::server::wire::requests::SettingsInput;
use crate::mcp::Mode;

const MAX_LINE: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

/// The settings read from the parent process at startup.
pub struct Startup {
    pub limits: Limits,
    pub mcp_mode: Mode,
}

/// Reads the first stdin line within 10 seconds and parses the settings.
pub fn read_startup() -> Result<Startup, CoreError> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(read_first_line());
    });
    let bytes = match receiver.recv_timeout(TIMEOUT) {
        Ok(result) => result?,
        Err(RecvTimeoutError::Timeout) => {
            return Err(CoreError::new(
                ErrorCode::BackendFailed,
                "The parent did not send settings in time.",
            ));
        }
        Err(RecvTimeoutError::Disconnected) => return Err(invalid_line()),
    };
    parse_startup(&bytes)
}

fn read_first_line() -> Result<Vec<u8>, CoreError> {
    let stdin = std::io::stdin();
    let lock = stdin.lock();
    let mut limited = lock.take((MAX_LINE + 2) as u64);
    let mut buffer = Vec::new();
    limited
        .read_until(b'\n', &mut buffer)
        .map_err(|_| CoreError::new(ErrorCode::BackendFailed, "Settings could not be read."))?;
    if buffer.last() == Some(&b'\n') {
        buffer.pop();
        if buffer.last() == Some(&b'\r') {
            buffer.pop();
        }
    }
    if buffer.len() > MAX_LINE {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "The first line is too long.",
        ));
    }
    if buffer.is_empty() {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "The parent did not send settings.",
        ));
    }
    Ok(buffer)
}

fn parse_startup(bytes: &[u8]) -> Result<Startup, CoreError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid_line())?;
    let line: FirstLine = serde_json::from_str(text).map_err(|_| invalid_line())?;
    if line.protocol != 1 {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            "The protocol version is not supported.",
        ));
    }
    let mcp_mode = line.settings.to_mcp_mode()?;
    let limits = line.settings.to_limits();
    limits.validate()?;
    Ok(Startup { limits, mcp_mode })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FirstLine {
    protocol: u32,
    settings: SettingsInput,
}

fn invalid_line() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "The first line is not valid.")
}
