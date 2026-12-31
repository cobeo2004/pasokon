//! Output and exit codes for `exec`.

use std::process::ExitCode;

use serde_json::Value;

use super::{bad_answer, stderr_line};
use crate::client::ClientError;

/// Reads the two streams of an `exec` result.
pub fn exec_streams(result: &Value) -> Result<(&str, &str), ClientError> {
    let stdout = result
        .get("stdout")
        .and_then(Value::as_str)
        .ok_or_else(bad_answer)?;
    let stderr = result
        .get("stderr")
        .and_then(Value::as_str)
        .ok_or_else(bad_answer)?;
    Ok((stdout, stderr))
}

/// Writes the human-mode `exec` notices for dropped output and a time-out.
pub fn exec_notices(result: &Value) {
    let dropped = result
        .get("droppedBytes")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if dropped > 0 {
        stderr_line(&format!(
            "pasokon: {dropped} bytes of output were left out."
        ));
    }
    if result
        .get("timedOut")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        stderr_line("pasokon: the command ran out of time.");
    }
}

/// Returns the human-mode exit code for an `exec` result.
pub fn exec_exit_code(result: &Value) -> ExitCode {
    if result
        .get("timedOut")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return ExitCode::from(124);
    }
    if let Some(name) = result.get("signal").and_then(Value::as_str) {
        return signal_exit(name);
    }
    let code = result.get("exitCode").and_then(Value::as_i64).or_else(|| {
        result
            .get("exitCode")
            .and_then(Value::as_u64)
            .and_then(|value| i64::try_from(value).ok())
    });
    match code {
        Some(code) => ExitCode::from(code.rem_euclid(256) as u8),
        None => ExitCode::from(1),
    }
}

fn signal_exit(name: &str) -> ExitCode {
    match signal_number(name) {
        Some(number) => ExitCode::from((128 + number).min(255) as u8),
        None => ExitCode::from(1),
    }
}

fn signal_number(name: &str) -> Option<u32> {
    let upper = name.trim().to_ascii_uppercase();
    let key = upper.strip_prefix("SIG").unwrap_or(&upper);
    signal_table(key)
}

#[cfg(target_os = "macos")]
fn signal_table(name: &str) -> Option<u32> {
    Some(match name {
        "HUP" => 1,
        "INT" => 2,
        "QUIT" => 3,
        "ILL" => 4,
        "TRAP" => 5,
        "ABRT" => 6,
        "BUS" => 10,
        "FPE" => 8,
        "KILL" => 9,
        "USR1" => 30,
        "SEGV" => 11,
        "USR2" => 31,
        "PIPE" => 13,
        "ALRM" => 14,
        "TERM" => 15,
        "URG" => 16,
        "STOP" => 17,
        "TSTP" => 18,
        "CONT" => 19,
        "CHLD" => 20,
        "TTIN" => 21,
        "TTOU" => 22,
        "IO" => 23,
        "XCPU" => 24,
        "XFSZ" => 25,
        "VTALRM" => 26,
        "PROF" => 27,
        "WINCH" => 28,
        "SYS" => 12,
        _ => return None,
    })
}

#[cfg(not(target_os = "macos"))]
fn signal_table(name: &str) -> Option<u32> {
    Some(match name {
        "HUP" => 1,
        "INT" => 2,
        "QUIT" => 3,
        "ILL" => 4,
        "TRAP" => 5,
        "ABRT" => 6,
        "BUS" => 7,
        "FPE" => 8,
        "KILL" => 9,
        "USR1" => 10,
        "SEGV" => 11,
        "USR2" => 12,
        "PIPE" => 13,
        "ALRM" => 14,
        "TERM" => 15,
        "STKFLT" => 16,
        "CHLD" => 17,
        "CONT" => 18,
        "STOP" => 19,
        "TSTP" => 20,
        "TTIN" => 21,
        "TTOU" => 22,
        "URG" => 23,
        "XCPU" => 24,
        "XFSZ" => 25,
        "VTALRM" => 26,
        "PROF" => 27,
        "WINCH" => 28,
        "IO" => 29,
        "PWR" => 30,
        "SYS" => 31,
        _ => return None,
    })
}
