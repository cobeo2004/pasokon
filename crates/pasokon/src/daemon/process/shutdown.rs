//! Shutdown signals, stdin watching and the ordered close sequence.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, ErrorCode};
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::daemon::Hub;
use crate::daemon::auth;
use crate::daemon::log;

/// The first stop signal and later second-signal watcher.
pub struct Signals {
    interrupt: Signal,
    terminate: Signal,
    stdin_closed: Option<oneshot::Receiver<()>>,
}

impl Signals {
    /// Installs the SIGINT and SIGTERM handlers.
    pub fn new() -> Result<Self, CoreError> {
        let interrupt = signal(SignalKind::interrupt()).map_err(|_| signal_error())?;
        let terminate = signal(SignalKind::terminate()).map_err(|_| signal_error())?;
        Ok(Self {
            interrupt,
            terminate,
            stdin_closed: None,
        })
    }

    /// Starts a plain thread that reports when stdin reaches end of file.
    pub fn watch_stdin(&mut self) {
        let (sender, receiver) = oneshot::channel();
        self.stdin_closed = Some(receiver);
        std::thread::spawn(move || {
            drain_stdin();
            let _ = sender.send(());
        });
    }

    /// Waits for the first signal or for stdin to close.
    pub async fn first_event(&mut self) {
        match self.stdin_closed.as_mut() {
            Some(stdin) => tokio::select! {
                _ = self.interrupt.recv() => {}
                _ = self.terminate.recv() => {}
                _ = &mut *stdin => {}
            },
            None => tokio::select! {
                _ = self.interrupt.recv() => {}
                _ = self.terminate.recv() => {}
            },
        }
    }

    /// Waits for a second SIGINT or SIGTERM while closing.
    pub async fn second_signal(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

fn drain_stdin() {
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    let mut buffer = [0u8; 4096];
    loop {
        match std::io::Read::read(&mut lock, &mut buffer) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
    }
}

/// Deletes our daemon file, cancels the token, closes the hub and saves.
pub async fn stop(hub: &Arc<Hub>, shutdown: &CancellationToken, data_dir: &Path, pid: u32) {
    auth::remove_if_pid(data_dir, pid);
    shutdown.cancel();
    hub.close(Duration::from_secs(30)).await;
    log::close();
}

fn signal_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The service could not listen for signals.",
    )
}
