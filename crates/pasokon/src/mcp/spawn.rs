//! Starting one script child, reading its lines and killing it.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio_util::sync::CancellationToken;

use super::wire::{ChildLine, FinalLine, ScriptLine};

/// How one child run ended.
pub enum Outcome {
    Final(FinalLine),
    Cancelled,
    Failed,
}

/// Starts one child, writes its line, reads its output and kills it when needed.
pub async fn run(
    program: &Path,
    line: &ScriptLine,
    cancel: CancellationToken,
    waiting: Arc<AtomicBool>,
) -> Outcome {
    let payload = match serde_json::to_vec(line) {
        Ok(mut bytes) => {
            bytes.push(b'\n');
            bytes
        }
        Err(_) => return Outcome::Failed,
    };
    let mut command = Command::new(program);
    command
        .arg("script-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => return Outcome::Failed,
    };
    let Some(mut stdin) = child.stdin.take() else {
        kill_and_wait(&mut child).await;
        return Outcome::Failed;
    };
    let Some(stdout) = child.stdout.take() else {
        drop(stdin);
        kill_and_wait(&mut child).await;
        return Outcome::Failed;
    };
    let written = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        result = write_line(&mut stdin, &payload) => Some(result),
    };
    match written {
        None => {
            drop(stdin);
            kill_and_wait(&mut child).await;
            return Outcome::Cancelled;
        }
        Some(Err(_)) => {
            drop(stdin);
            let _ = child.wait().await;
            return if cancel.is_cancelled() {
                Outcome::Cancelled
            } else {
                Outcome::Failed
            };
        }
        Some(Ok(())) => {}
    }
    let mut reader = BufReader::new(stdout);
    let mut text = String::new();
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                drop(stdin);
                kill_and_wait(&mut child).await;
                return Outcome::Cancelled;
            }
            read = reader.read_line(&mut text) => match read {
                Ok(0) => {
                    drop(stdin);
                    let _ = child.wait().await;
                    return if cancel.is_cancelled() {
                        Outcome::Cancelled
                    } else {
                        Outcome::Failed
                    };
                }
                Ok(_) => {
                    let parsed: Result<ChildLine, _> = serde_json::from_str(text.trim_end());
                    text.clear();
                    match parsed {
                        Ok(ChildLine::Waiting(line)) if line.waiting => {
                            waiting.store(true, Ordering::SeqCst);
                        }
                        Ok(ChildLine::Final(line)) => {
                            drop(stdin);
                            let reaped = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
                            if reaped.is_err() {
                                kill_and_wait(&mut child).await;
                            }
                            return Outcome::Final(line);
                        }
                        _ => {
                            drop(stdin);
                            kill_and_wait(&mut child).await;
                            return Outcome::Failed;
                        }
                    }
                }
                Err(_) => {
                    drop(stdin);
                    kill_and_wait(&mut child).await;
                    return if cancel.is_cancelled() {
                        Outcome::Cancelled
                    } else {
                        Outcome::Failed
                    };
                }
            }
        }
    }
}

async fn write_line(stdin: &mut ChildStdin, bytes: &[u8]) -> std::io::Result<()> {
    stdin.write_all(bytes).await?;
    stdin.flush().await
}

async fn kill_and_wait(child: &mut Child) {
    let _ = child.start_kill();
    let _ = child.wait().await;
}
