//! The Mac's clipboard through pbpaste and pbcopy.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use pasokon_core::{CoreError, ErrorCode, Private};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};

/// The largest clipboard text moved in either direction, in bytes.
pub(crate) const MAX_TEXT_BYTES: usize = 1024 * 1024;

const DEFAULT_LIMIT: Duration = Duration::from_secs(5);
const TOO_LARGE: &str = "The clipboard holds more than 1 MB of text.";
const NOT_TEXT: &str = "Your clipboard could not be read as text.";
const READ_FAILED: &str = "Your clipboard could not be read.";
const WRITE_REFUSED: &str = "That computer's clipboard could not be copied as text.";
const WRITE_FAILED: &str = "Your clipboard could not be changed.";

/// The two Mac clipboard tools, always run by absolute path.
pub(crate) struct HostClipboard {
    read: PathBuf,
    write: PathBuf,
    limit: Duration,
}

impl Default for HostClipboard {
    fn default() -> Self {
        Self::new(
            PathBuf::from("/usr/bin/pbpaste"),
            PathBuf::from("/usr/bin/pbcopy"),
        )
    }
}

impl HostClipboard {
    /// Builds a clipboard using the two tool paths and a five second limit.
    pub(crate) fn new(read: PathBuf, write: PathBuf) -> Self {
        Self {
            read,
            write,
            limit: DEFAULT_LIMIT,
        }
    }

    /// Builds a clipboard with its own two tool paths and limit.
    #[cfg(feature = "testing")]
    pub(crate) fn with_limit(read: PathBuf, write: PathBuf, limit: Duration) -> Self {
        Self { read, write, limit }
    }

    /// Builds a clipboard whose tools do not exist, for test servers.
    #[cfg(feature = "testing")]
    pub(crate) fn missing() -> Self {
        Self::new(
            PathBuf::from("/dev/null/pasokon-pbpaste"),
            PathBuf::from("/dev/null/pasokon-pbcopy"),
        )
    }

    /// Reads the clipboard text, treating RTF and EPS fallbacks as empty.
    pub(crate) async fn read(&self) -> Result<Private, CoreError> {
        let mut command = Command::new(&self.read);
        command
            .arg("-Prefer")
            .arg("txt")
            .env_clear()
            .env("LC_ALL", "en_US.UTF-8")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(|_| read_failed())?;
        let deadline = tokio::time::Instant::now() + self.limit;
        let Some(stdout) = child.stdout.take() else {
            stop(&mut child).await;
            return Err(read_failed());
        };
        let mut bytes = Vec::new();
        let read = async {
            let mut limited = stdout.take((MAX_TEXT_BYTES + 1) as u64);
            limited.read_to_end(&mut bytes).await
        };
        match tokio::time::timeout_at(deadline, read).await {
            Ok(Ok(_)) => {}
            Ok(Err(_)) | Err(_) => {
                stop(&mut child).await;
                return Err(read_failed());
            }
        }
        if bytes.len() > MAX_TEXT_BYTES {
            stop(&mut child).await;
            return Err(too_large());
        }
        match tokio::time::timeout_at(deadline, child.wait()).await {
            Ok(Ok(status)) if status.success() => {}
            Ok(Ok(_)) => return Err(read_failed()),
            Ok(Err(_)) => {
                stop(&mut child).await;
                return Err(read_failed());
            }
            Err(_) => {
                stop(&mut child).await;
                return Err(read_failed());
            }
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| CoreError::new(ErrorCode::InvalidInput, NOT_TEXT))?;
        if text.starts_with("{\\rtf") || text.starts_with("%!PS-Adobe") {
            return Ok(Private::new(String::new()));
        }
        Ok(Private::new(text))
    }

    /// Replaces the clipboard text, refusing text pbcopy would read as another type.
    pub(crate) async fn write(&self, text: &Private) -> Result<(), CoreError> {
        let value = text.expose();
        if value.starts_with("{\\rtf") || value.starts_with("%!PS") {
            return Err(CoreError::new(ErrorCode::InvalidInput, WRITE_REFUSED));
        }
        let mut command = Command::new(&self.write);
        command
            .env_clear()
            .env("LC_ALL", "en_US.UTF-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(|_| write_failed())?;
        let deadline = tokio::time::Instant::now() + self.limit;
        let Some(mut stdin) = child.stdin.take() else {
            stop(&mut child).await;
            return Err(write_failed());
        };
        let write = async {
            stdin.write_all(value.as_bytes()).await?;
            stdin.shutdown().await
        };
        match tokio::time::timeout_at(deadline, write).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) | Err(_) => {
                stop(&mut child).await;
                return Err(write_failed());
            }
        }
        match tokio::time::timeout_at(deadline, child.wait()).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            Ok(Ok(_)) => Err(write_failed()),
            Ok(Err(_)) => {
                stop(&mut child).await;
                Err(write_failed())
            }
            Err(_) => {
                stop(&mut child).await;
                Err(write_failed())
            }
        }
    }
}

/// Returns the fixed error for text over the clipboard limit.
pub(crate) fn too_large() -> CoreError {
    CoreError::new(ErrorCode::FileTooLarge, TOO_LARGE)
}

fn read_failed() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, READ_FAILED)
}

fn write_failed() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, WRITE_FAILED)
}

async fn stop(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}
