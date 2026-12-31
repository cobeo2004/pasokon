//! What the CLI prints and which exit codes it uses.

mod exec;
mod file;

use std::io::Write;
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::client::ClientError;

pub use exec::{exec_exit_code, exec_notices, exec_streams};
pub use file::{fs_read_bytes, screenshot_json, screenshot_line, screenshot_save};

/// Writes bytes to stdout and flushes, reporting a closed stream as `Err`.
pub fn stdout_bytes(bytes: &[u8]) -> Result<(), ()> {
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    lock.write_all(bytes)
        .and_then(|()| lock.flush())
        .map_err(|_| ())
}

/// Writes bytes to stderr, ignoring a closed stream.
pub fn stderr_bytes(bytes: &[u8]) {
    let stderr = std::io::stderr();
    let mut lock = stderr.lock();
    let _ = lock.write_all(bytes);
    let _ = lock.flush();
}

/// Writes one line to stderr, ignoring a closed stream.
pub fn stderr_line(line: &str) {
    let mut text = String::with_capacity(line.len() + 1);
    text.push_str(line);
    text.push('\n');
    stderr_bytes(text.as_bytes());
}

/// Writes exactly one line of compact JSON to stdout.
pub fn json_line(value: &Value) -> Result<(), ()> {
    let mut text = serde_json::to_string(value).map_err(|_| ())?;
    text.push('\n');
    stdout_bytes(text.as_bytes())
}

/// Writes one readable JSON value to stdout, or nothing for `{}`.
pub fn human_json(value: &Value) -> Result<(), ()> {
    if value.as_object().is_some_and(|map| map.is_empty()) {
        return Ok(());
    }
    let mut text = serde_json::to_string_pretty(value).map_err(|_| ())?;
    text.push('\n');
    stdout_bytes(text.as_bytes())
}

/// Writes the error envelope as one JSON line on stdout.
pub fn error_json(error: &ClientError) -> Result<(), ()> {
    json_line(&json!({
        "error": {"code": &error.code, "message": &error.message}
    }))
}

/// Prints an error as one stderr line without private text.
pub fn error_text(error: &ClientError) {
    stderr_line(&format!("pasokon: {} ({})", error.message, error.code));
}

/// Reports bad usage with clap-shaped text on stderr.
pub fn usage_error(message: &str) -> ExitCode {
    let mut command = <super::args::Cli as clap::CommandFactory>::command();
    let error = command.error(clap::error::ErrorKind::InvalidValue, message.to_string());
    super::print_clap_error(error)
}

fn bad_answer() -> ClientError {
    ClientError::new(
        "backend_failed",
        "The service gave an answer pasokon does not understand.",
    )
}
