//! One-line stderr logging that never accepts names, paths, notes or tokens.

use std::io::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use pasokon_core::{ErrorCode, SpaceId};

/// Optional detail on a log line: an error code or a Space id.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// A pasokon error code.
    Code(ErrorCode),
    /// A Space id.
    Space(SpaceId),
}

/// Writes a log line for starting the daemon.
pub fn start() {
    write_line("start", None);
}

/// Writes a log line after the daemon is ready.
pub fn ready() {
    write_line("ready", None);
}

/// Writes a log line after the daemon has closed.
pub fn close() {
    write_line("close", None);
}

/// Writes a log line when the MCP mode file could not be written.
pub fn mcp_file_failed() {
    write_line("mcp_file_failed", None);
}

/// Writes a log line when a person opens a Space's Mac port.
pub fn port_opened(id: SpaceId) {
    write_line("port_opened", Some(Detail::Space(id)));
}

/// Writes a log line when a person closes a Space's Mac port.
pub fn port_closed(id: SpaceId) {
    write_line("port_closed", Some(Detail::Space(id)));
}

/// Writes a log line when closing a Space's Mac port failed.
pub fn port_close_failed(id: SpaceId) {
    write_line("port_close_failed", Some(Detail::Space(id)));
}

/// Writes a log line for a refused HTTP request with its status only.
pub fn refused(status: u16) {
    let mut text = String::new();
    text.push_str(&status.to_string());
    write_raw("refused", Some(&text));
}

/// Writes a log line for an operation that failed with its code only.
pub fn operation_failed(code: ErrorCode) {
    write_raw("operation_failed", Some(code_name(code)));
}

/// Writes a log line with an event name and an optional typed detail.
pub fn write_line(event: &'static str, detail: Option<Detail>) {
    match detail {
        Some(Detail::Code(code)) => write_raw(event, Some(code_name(code))),
        Some(Detail::Space(id)) => write_raw(event, Some(&id.to_string())),
        None => write_raw(event, None),
    }
}

fn write_raw(event: &'static str, detail: Option<&str>) {
    let mut line = format!("{} {}", timestamp(), event);
    if let Some(detail) = detail {
        line.push(' ');
        line.push_str(detail);
    }
    #[cfg(feature = "testing")]
    capture::push(&line);
    line.push('\n');
    let stderr = std::io::stderr();
    let mut lock = stderr.lock();
    let _ = lock.write_all(line.as_bytes());
}

#[cfg(feature = "testing")]
mod capture {
    use std::sync::Mutex;

    static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    pub(super) fn start() {
        match LINES.lock() {
            Ok(mut lines) => lines.clear(),
            Err(poisoned) => poisoned.into_inner().clear(),
        }
    }

    pub(super) fn push(line: &str) {
        match LINES.lock() {
            Ok(mut lines) => lines.push(line.to_string()),
            Err(poisoned) => poisoned.into_inner().push(line.to_string()),
        }
    }

    pub(super) fn take() -> Vec<String> {
        match LINES.lock() {
            Ok(mut lines) => std::mem::take(&mut *lines),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        }
    }
}

/// Clears the test log capture.
#[cfg(feature = "testing")]
pub fn capture_start() {
    capture::start();
}

/// Returns and clears the test log capture.
#[cfg(feature = "testing")]
pub fn capture_take() -> Vec<String> {
    capture::take()
}

/// Returns the snake_case name of an error code.
pub fn code_name(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::HumanInControl => "human_in_control",
        ErrorCode::TakeoverTimeout => "takeover_timeout",
        ErrorCode::SpaceBusy => "space_busy",
        ErrorCode::SpaceNotFound => "space_not_found",
        ErrorCode::SpaceNotRunning => "space_not_running",
        ErrorCode::SpaceLimitReached => "space_limit_reached",
        ErrorCode::NotEnoughMemory => "not_enough_memory",
        ErrorCode::InvalidInput => "invalid_input",
        ErrorCode::StaleLease => "stale_lease",
        ErrorCode::FileTooLarge => "file_too_large",
        ErrorCode::SyncTooLarge => "sync_too_large",
        ErrorCode::SyncFailed => "sync_failed",
        ErrorCode::ManifestInvalid => "manifest_invalid",
        ErrorCode::PathNotAllowed => "path_not_allowed",
        ErrorCode::OriginMismatch => "origin_mismatch",
        ErrorCode::PortBlocked => "port_blocked",
        ErrorCode::DaemonNotRunning => "daemon_not_running",
        ErrorCode::VersionMismatch => "version_mismatch",
        ErrorCode::BackendFailed => "backend_failed",
    }
}

fn timestamp() -> String {
    let millis = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_millis(),
        Err(_) => 0,
    };
    let seconds = millis / 1_000;
    let ms = millis % 1_000;
    let day_seconds = seconds % 86_400;
    let days = (seconds / 86_400) as i64;
    let (year, month, day) = civil_from_days(days);
    let hour = day_seconds / 3_600;
    let minute = (day_seconds % 3_600) / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{ms:03}Z")
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days.saturating_add(719_468);
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    (year, month, day)
}
