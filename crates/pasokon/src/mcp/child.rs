//! The hidden `pasokon script-worker` child process.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use super::answer;
use super::wire::{ChildLine, FinalLine, ScriptLine, WaitingLine, WireImage};
use crate::client::DaemonClient;
use crate::codemode::{self, Report};

const CANCEL_WAIT: Duration = Duration::from_secs(2);

/// Runs one script child until its script ends or stdin ends.
pub fn run() -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return ExitCode::from(1),
    };
    let code = runtime.block_on(run_async());
    runtime.shutdown_background();
    code
}

async fn run_async() -> ExitCode {
    let mut stdin = BufReader::new(tokio::io::stdin());
    let mut line = String::new();
    match stdin.read_line(&mut line).await {
        Ok(0) | Err(_) => return ExitCode::from(1),
        Ok(_) => {}
    }
    let line: ScriptLine = match serde_json::from_str(&line) {
        Ok(line) => line,
        Err(_) => return ExitCode::from(1),
    };
    let cancel = CancellationToken::new();
    let watcher_cancel = cancel.clone();
    tokio::spawn(async move {
        let mut buffer = [0u8; 128];
        loop {
            match stdin.read(&mut buffer).await {
                Ok(0) | Err(_) => {
                    watcher_cancel.cancel();
                    return;
                }
                Ok(_) => {}
            }
        }
    });
    let client = DaemonClient::new(line.agent, line.space);
    let on_takeover: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {
        write_line(&ChildLine::Waiting(WaitingLine { waiting: true }));
    });
    let timeout = Duration::from_secs(line.timeout_seconds);
    let run = codemode::run_with(
        &client,
        line.script,
        timeout,
        cancel.clone(),
        Some(on_takeover),
    );
    let report = tokio::select! {
        biased;
        report = run => report,
        () = left_behind(&cancel) => return ExitCode::SUCCESS,
    };
    write_line(&ChildLine::Final(final_line(&report)));
    ExitCode::SUCCESS
}

/// Returns 2 s after the end of stdin: nobody reads the answer, and the daemon may be slow.
async fn left_behind(cancel: &CancellationToken) {
    cancel.cancelled().await;
    tokio::time::sleep(CANCEL_WAIT).await;
}

fn final_line(report: &Report) -> FinalLine {
    let text = answer::compact(&answer::report_value(report));
    let images = report
        .images
        .iter()
        .map(|image| WireImage {
            mime_type: image.mime_type.clone(),
            data: base64::engine::general_purpose::STANDARD.encode(&image.bytes),
        })
        .collect();
    FinalLine {
        ok: report.ok,
        text,
        images,
    }
}

fn write_line(line: &ChildLine) {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = serde_json::to_writer(&mut out, line);
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}
