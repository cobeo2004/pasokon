//! The daemon process entry point and its ordered startup and shutdown.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use pasokon_core::{CoreError, ErrorCode, Limits};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use super::{args, environment, folder, lock, parent, shutdown};
use crate::backend::cua::{CuaHome, DockerBackend};
use crate::daemon::clock::SystemClock;
use crate::daemon::server::RunningServer;
use crate::daemon::{Hub, Store, auth, log, run_timers};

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
    let limits = parent::read_startup()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|_| runtime_error())?;
    runtime.block_on(serve(data_dir, limits, cua_home))
}

async fn serve(data_dir: PathBuf, limits: Limits, cua_home: CuaHome) -> Result<(), CoreError> {
    let pid = std::process::id();
    let backend = DockerBackend::open(cua_home)?;
    let store = Store::new(data_dir.join("state.json"));
    let hub = Hub::open(
        Arc::new(backend),
        store,
        limits,
        Arc::new(SystemClock::new()),
    )
    .await?;
    let shutdown_token = CancellationToken::new();
    let _timers = tokio::spawn(run_timers(Arc::clone(&hub), shutdown_token.clone()));
    let server =
        RunningServer::start_with_shutdown(Arc::clone(&hub), shutdown_token.clone()).await?;
    let mut signals = shutdown::Signals::new()?;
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
    let stopping = shutdown::stop(&hub, &shutdown_token, &data_dir, pid);
    tokio::pin!(stopping);
    tokio::select! {
        _ = &mut stopping => {}
        _ = signals.second_signal() => std::process::exit(1),
    }
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), server.wait()).await;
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
