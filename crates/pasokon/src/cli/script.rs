//! The `pasokon run` command: reading a script, signals, pictures and output.

use std::fs::File;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::args::RunArgs;
use super::output;
use crate::client::{self, ClientError, DaemonClient};
use crate::codemode::limits::{
    DEFAULT_TIMEOUT_SECONDS, MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS, SCRIPT_BYTES,
};
use crate::codemode::{self, Report};

enum ReadError {
    Usage(String),
    Client(ClientError),
}

pub(super) fn run(args: &RunArgs, space: Option<&str>, json: bool) -> ExitCode {
    match (args.file.is_some(), args.script.is_some()) {
        (true, false) | (false, true) => {}
        _ => return output::usage_error("give exactly one script: a file, - or -e"),
    }
    let seconds = args.timeout.unwrap_or(DEFAULT_TIMEOUT_SECONDS);
    if !(MIN_TIMEOUT_SECONDS..=MAX_TIMEOUT_SECONDS).contains(&seconds) {
        return output::usage_error("the timeout must be from 1 to 300 seconds");
    }
    let script = match read_script(args) {
        Ok(script) => script,
        Err(ReadError::Usage(message)) => return output::usage_error(&message),
        Err(ReadError::Client(error)) => {
            return print_failure(&error.code, &error.message, json);
        }
    };
    if let Some(dir) = &args.out_dir
        && let Err(error) = output::check_out_dir(dir)
    {
        return print_failure(&error.code, &error.message, json);
    }
    let lookup = |name: &str| std::env::var(name).ok();
    let agent = client::agent(lookup);
    let cwd = std::env::current_dir().ok();
    let space = client::space(lookup, space, cwd.as_deref());
    let daemon = DaemonClient::new(agent, space);
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return print_failure("backend_failed", "The command could not start.", json),
    };
    runtime.block_on(execute(
        &daemon,
        script,
        Duration::from_secs(seconds),
        args.out_dir.as_deref(),
        json,
    ))
}

fn read_script(args: &RunArgs) -> Result<String, ReadError> {
    match (args.file.as_deref(), args.script.as_deref()) {
        (Some("-"), None) => stdin_script(),
        (Some(path), None) => file_script(Path::new(path)),
        (None, Some(script)) => {
            if script.len() > SCRIPT_BYTES {
                return Err(ReadError::Client(ClientError::new(
                    "file_too_large",
                    "The input is too large.",
                )));
            }
            Ok(script.to_string())
        }
        _ => Err(ReadError::Usage(
            "give exactly one script: a file, - or -e".to_string(),
        )),
    }
}

fn file_script(path: &Path) -> Result<String, ReadError> {
    let file = File::open(path).map_err(|_| {
        ReadError::Client(ClientError::new(
            "invalid_input",
            "The script could not be read.",
        ))
    })?;
    read_limited(file)
}

fn stdin_script() -> Result<String, ReadError> {
    if std::io::stdin().is_terminal() {
        return Err(ReadError::Usage(
            "content is needed on stdin, but stdin is a terminal".to_string(),
        ));
    }
    read_limited(std::io::stdin())
}

fn read_limited(reader: impl Read) -> Result<String, ReadError> {
    let mut bytes = Vec::new();
    reader
        .take(SCRIPT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| {
            ReadError::Client(ClientError::new(
                "invalid_input",
                "The script could not be read.",
            ))
        })?;
    if bytes.len() > SCRIPT_BYTES {
        return Err(ReadError::Client(ClientError::new(
            "file_too_large",
            "The input is too large.",
        )));
    }
    String::from_utf8(bytes).map_err(|_| {
        ReadError::Client(ClientError::new("invalid_input", "The input is not valid."))
    })
}

async fn execute(
    daemon: &DaemonClient,
    script: String,
    timeout: Duration,
    out_dir: Option<&Path>,
    json: bool,
) -> ExitCode {
    let signal = Arc::new(AtomicU32::new(0));
    let cancel = CancellationToken::new();
    let signal_state = Arc::clone(&signal);
    let signal_cancel = cancel.clone();
    tokio::spawn(async move {
        let (mut interrupt, mut terminate) = match (
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()),
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()),
        ) {
            (Ok(interrupt), Ok(terminate)) => (interrupt, terminate),
            _ => return,
        };
        let first = tokio::select! {
            _ = interrupt.recv() => 2u32,
            _ = terminate.recv() => 15u32,
        };
        signal_state.store(first, Ordering::SeqCst);
        signal_cancel.cancel();
        let second = tokio::select! {
            _ = interrupt.recv() => 2u32,
            _ = terminate.recv() => 15u32,
        };
        std::process::exit(128 + second as i32);
    });
    let waiting: Arc<dyn Fn() + Send + Sync> =
        Arc::new(|| output::stderr_line("Waiting for a person."));
    let report = codemode::run_with(daemon, script, timeout, cancel, Some(waiting)).await;
    let note_waiting = report.note_waiting;
    let mut paths: Vec<Option<PathBuf>> = Vec::new();
    let mut save_failed = false;
    if let Some(dir) = out_dir {
        for image in &report.images {
            match output::save_picture(dir, &image.bytes) {
                Ok(path) => paths.push(Some(path)),
                Err(()) => {
                    paths.push(None);
                    save_failed = true;
                }
            }
        }
    }
    let mut value = report_value(&report);
    if !paths.is_empty()
        && let Some(images) = value.get_mut("images").and_then(Value::as_array_mut)
    {
        for (entry, path) in images.iter_mut().zip(paths) {
            if let Some(path) = path
                && let Some(object) = entry.as_object_mut()
            {
                object.insert("path".to_string(), json!(path.to_string_lossy()));
            }
        }
    }
    let printed = if json {
        output::json_line(&value)
    } else {
        output::human_json(&value)
    };
    let signal_code = signal.load(Ordering::SeqCst);
    super::run::note_line(note_waiting);
    if save_failed {
        output::stderr_line("pasokon: A picture could not be saved.");
    }
    if signal_code != 0 {
        return ExitCode::from((128 + signal_code).min(255) as u8);
    }
    if printed.is_err() || save_failed || !report.ok {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn report_value(report: &Report) -> Value {
    match serde_json::to_value(report) {
        Ok(value) => value,
        Err(_) => json!({
            "ok": false,
            "error": {"code": "backend_failed", "message": "The report could not be printed."},
            "logs": [],
            "callsMade": 0,
            "images": [],
        }),
    }
}

fn print_failure(code: &str, message: &str, json: bool) -> ExitCode {
    let value = report_value(&Report::fixed(code, message));
    let printed = if json {
        output::json_line(&value)
    } else {
        output::human_json(&value)
    };
    let _ = printed;
    ExitCode::from(1)
}
