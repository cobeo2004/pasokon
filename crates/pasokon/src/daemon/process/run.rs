//! The daemon process entry point and its ordered startup and shutdown.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use pasokon_core::{CoreError, ErrorCode, Limits};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use super::{args, environment, folder, lock, mcp_file, parent, shutdown};
use crate::backend::cua::{CuaHome, DockerBackend};
use crate::daemon::clock::SystemClock;
use crate::daemon::server::RunningServer;
use crate::daemon::{Hub, Store, auth, log, run_timers};
use crate::mcp::Mode;

/// Runs `pasokon daemon` and returns the process exit code.
pub fn run_daemon(args: Vec<OsString>) -> ExitCode {
    let parsed = match args::parse(&args) {
        Ok(parsed) => parsed,
        Err(()) => {
            print_usage();
            return ExitCode::from(2);
        }
    };
    match start(parsed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            print_ready_false(&error);
            ExitCode::from(1)
        }
    }
}

fn start(parsed: args::DaemonArgs) -> Result<(), CoreError> {
    let data_dir = folder::resolve_data_dir(parsed.data_dir)?;
    environment::ensure(&data_dir)?;
    let user_home = folder::user_home()?;
    let cua_home = CuaHome::check(&data_dir.join("cua"), &user_home, |name| {
        std::env::var_os(name)
    })?;
    log::start();
    folder::ensure_dirs(&data_dir)?;
    let _lock = lock::acquire(&data_dir.join("daemon.lock"))?;
    auth::remove(&data_dir);
    let startup = parent::read_startup()?;
    if mcp_file::write(&data_dir, startup.mcp_mode).is_err() {
        log::mcp_file_failed();
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|_| runtime_error())?;
    // Only now: until here SIGTERM keeps its default action and ends the waits above at once.
    let mut signals = runtime.block_on(async { shutdown::Signals::new() })?;
    signals.watch_stdin();
    run_runtime(
        runtime,
        serve(
            data_dir,
            startup.limits,
            startup.mcp_mode,
            cua_home,
            signals,
        ),
    )
}

fn run_runtime<F>(runtime: tokio::runtime::Runtime, future: F) -> F::Output
where
    F: std::future::Future,
{
    let output = runtime.block_on(future);
    // A blocked thread, such as a path on a dead mount, must not keep the lock.
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    output
}

async fn serve(
    data_dir: PathBuf,
    limits: Limits,
    mcp_mode: Mode,
    cua_home: CuaHome,
    mut signals: shutdown::Signals,
) -> Result<(), CoreError> {
    let pid = std::process::id();
    let backend = DockerBackend::open(cua_home)?;
    let store = Store::new(data_dir.join("state.json"));
    let opening = Hub::open(
        Arc::new(backend),
        store,
        limits,
        Arc::new(SystemClock::new()),
    );
    let hub = tokio::select! {
        hub = opening => hub?,
        _ = signals.first_event() => return Ok(()),
    };
    hub.set_mcp_mode(mcp_mode);
    let shutdown_token = CancellationToken::new();
    let _timers = tokio::spawn(run_timers(Arc::clone(&hub), shutdown_token.clone()));
    let server =
        RunningServer::start_with_shutdown(Arc::clone(&hub), shutdown_token.clone()).await?;
    let version = env!("CARGO_PKG_VERSION");
    let info = auth::DaemonInfo {
        port: server.port(),
        pid,
        version,
        protocol: 1,
        token: server.agent_token(),
    };
    auth::write(&data_dir, &info)?;
    let ready = ReadyLine {
        ready: true,
        port: server.port(),
        operator_token: server.operator_token(),
        version,
        protocol: 1,
    };
    if print_json(&ready).is_err() {
        auth::remove_if_pid(&data_dir, pid);
        return Err(print_error());
    }
    log::ready();
    signals.first_event().await;
    let stopping = async {
        shutdown::stop(&hub, &shutdown_token, &data_dir, pid).await;
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), server.wait()).await;
    };
    tokio::pin!(stopping);
    tokio::select! {
        _ = &mut stopping => {}
        _ = signals.second_signal() => std::process::exit(1),
    }
    Ok(())
}

#[derive(Serialize)]
struct ReadyLine<'a> {
    ready: bool,
    port: u16,
    #[serde(rename = "operatorToken")]
    operator_token: &'a str,
    version: &'a str,
    protocol: u32,
}

#[derive(Serialize)]
struct ReadyFalse<'a> {
    ready: bool,
    error: ErrorDetail<'a>,
}

#[derive(Serialize)]
struct ErrorDetail<'a> {
    code: &'a str,
    message: &'a str,
}

fn print_ready_false(error: &CoreError) {
    let body = ReadyFalse {
        ready: false,
        error: ErrorDetail {
            code: log::code_name(error.code),
            message: &error.message,
        },
    };
    let _ = print_json(&body);
}

fn print_json<T: Serialize>(value: &T) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(value)
        .map_err(|_| std::io::Error::other("The line could not be built."))?;
    bytes.push(b'\n');
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    lock.write_all(&bytes)?;
    lock.flush()
}

fn print_usage() {
    let stderr = std::io::stderr();
    let mut lock = stderr.lock();
    let _ = writeln!(lock, "{}", args::USAGE);
}

fn runtime_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The service could not start its runtime.",
    )
}

fn print_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The ready line could not be written.",
    )
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    #[test]
    fn a_blocked_task_does_not_hold_up_the_end_by_more_than_two_seconds() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build();
        let Ok(runtime) = runtime else {
            return;
        };
        let started = Instant::now();
        super::run_runtime(runtime, async {
            let blocked = tokio::task::spawn_blocking(|| {
                std::thread::sleep(Duration::from_secs(10));
            });
            tokio::time::sleep(Duration::from_millis(20)).await;
            drop(blocked);
        });
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "ending took {:?}",
            started.elapsed()
        );
    }
}
