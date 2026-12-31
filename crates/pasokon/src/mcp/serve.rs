//! Runtime, signals, end of input and exit code of `pasokon mcp`.

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rmcp::service::serve_server_with_ct;
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;

use super::input;
use super::server::{Mode, Server};
use crate::client::{self, DaemonClient};

const PROGRESS_INTERVAL: Duration = Duration::from_secs(10);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

/// Runs the MCP server until stdin ends or a signal arrives.
pub fn run(mode: Mode, space_id: Option<&str>) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return ExitCode::from(1),
    };
    let code = runtime.block_on(run_async(mode, space_id));
    runtime.shutdown_background();
    code
}

async fn run_async(mode: Mode, space_id: Option<&str>) -> ExitCode {
    let shutdown = CancellationToken::new();
    let service_cancel = CancellationToken::new();
    let signal_hit = CancellationToken::new();
    let signal_number = Arc::new(AtomicU32::new(0));
    tokio::spawn(watch_signals(
        shutdown.clone(),
        service_cancel.clone(),
        signal_hit.clone(),
        Arc::clone(&signal_number),
    ));
    let agent = client::agent_with_fallback(env_lookup, format!("mcp-{}", std::process::id()));
    let cwd = std::env::current_dir().ok();
    let space = client::space(env_lookup, space_id, cwd.as_deref());
    let daemon = DaemonClient::new(agent, space);
    let program = match std::env::current_exe() {
        Ok(path) => path,
        Err(_) => std::path::PathBuf::from("pasokon"),
    };
    let server = Server::new(daemon, mode, shutdown.clone(), PROGRESS_INTERVAL, program);
    let transport = (input::stdin(shutdown.clone()), tokio::io::stdout());
    let running = match serve_server_with_ct(server, transport, service_cancel.clone()).await {
        Ok(running) => running,
        Err(_) => {
            let signal = signal_number.load(Ordering::SeqCst);
            if signal != 0 {
                return ExitCode::from(signal_exit(signal));
            }
            return ExitCode::from(1);
        }
    };
    let wait = running.waiting();
    tokio::pin!(wait);
    let mut finished = None;
    if signal_hit.is_cancelled() {
        let _ = tokio::time::timeout(SHUTDOWN_WAIT, &mut wait).await;
    } else {
        tokio::select! {
            biased;
            _ = signal_hit.cancelled() => {
                let _ = tokio::time::timeout(SHUTDOWN_WAIT, &mut wait).await;
            }
            value = &mut wait => {
                finished = Some(value);
            }
        }
    }
    let signal = signal_number.load(Ordering::SeqCst);
    if signal != 0 {
        return ExitCode::from(signal_exit(signal));
    }
    match finished {
        Some(Ok(_)) => ExitCode::SUCCESS,
        Some(Err(_)) => ExitCode::from(1),
        None => ExitCode::from(1),
    }
}

fn env_lookup(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn signal_exit(signal: u32) -> u8 {
    let code = 128u32.saturating_add(signal);
    if code <= 255 { code as u8 } else { 255 }
}

async fn watch_signals(
    shutdown: CancellationToken,
    service: CancellationToken,
    hit: CancellationToken,
    number: Arc<AtomicU32>,
) {
    let (mut interrupt, mut terminate) = match (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
    ) {
        (Ok(interrupt), Ok(terminate)) => (interrupt, terminate),
        _ => return,
    };
    let first = tokio::select! {
        _ = interrupt.recv() => 2u32,
        _ = terminate.recv() => 15u32,
    };
    number.store(first, Ordering::SeqCst);
    shutdown.cancel();
    service.cancel();
    hit.cancel();
    let second = tokio::select! {
        _ = interrupt.recv() => 2u32,
        _ = terminate.recv() => 15u32,
    };
    std::process::exit(128 + second as i32);
}
