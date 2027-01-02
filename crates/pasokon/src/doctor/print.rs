//! Plain and JSON output for `pasokon doctor`.

use std::io::Write;
use std::process::ExitCode;

use super::checks::{Report, Status};

/// Runs doctor, prints its report and returns the exit code.
pub fn run(json: bool) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return ExitCode::from(1),
    };
    let report = runtime.block_on(super::checks::check_all());
    let exit = if report.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    };
    let text = if json {
        match serde_json::to_string(&report) {
            Ok(line) => format!("{line}\n"),
            Err(_) => return ExitCode::from(1),
        }
    } else {
        plain(&report)
    };
    match write_stdout(&text) {
        Ok(()) => exit,
        Err(()) => ExitCode::from(1),
    }
}

fn plain(report: &Report) -> String {
    let mut text = String::new();
    for check in &report.checks {
        let label = match check.status {
            Status::Ok => "ok",
            Status::Failed => "fix",
            Status::OptionalMissing => "optional",
            Status::Skipped => "skipped",
        };
        text.push_str(&format!("{label:<10}{}", check.title));
        if !check.detail.is_empty() {
            text.push_str(": ");
            text.push_str(&check.detail);
        }
        text.push('\n');
        if let Some(command) = &check.command {
            text.push_str("  Run: ");
            text.push_str(command);
            text.push('\n');
        }
    }
    text
}

fn write_stdout(text: &str) -> Result<(), ()> {
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    lock.write_all(text.as_bytes())
        .and_then(|()| lock.flush())
        .map_err(|_| ())
}
