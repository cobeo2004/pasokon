//! Ending what is left of a server's process group after its shell has ended.

use std::time::Duration;

use cua_spacesd_client::Command;
use pasokon_core::CoreError;
use tokio_util::sync::CancellationToken;

use super::errors;
use crate::daemon::desktop::command::runner::{Capture, Limits, Request, run_raw};
use crate::daemon::desktop::command::stop_handle;
use crate::daemon::desktop::connection::Connection;

const PROGRAM: &str = include_str!("sweep.sh");
const SOMETHING_LEFT: i32 = 3;

/// Sends Term unless the group was `told` to end before, then Kill after `wait`, answering whether
/// anything was left.
///
/// Cua forgets a tag's group once its leader has ended, so this goes by the process group.
pub(crate) async fn run(
    connection: &Connection,
    pid: u32,
    told: bool,
    wait: Duration,
) -> Result<bool, CoreError> {
    let request = Request {
        command: Command::new("/bin/sh")
            .arg("-c")
            .arg(PROGRAM)
            .arg("sh")
            .arg(pid.to_string())
            .arg((wait.as_millis() / 100).to_string())
            .arg(if told { "0" } else { "TERM" }),
        limits: Limits {
            timeout: wait + connection.timeouts().request,
            grace: Duration::ZERO,
        },
        capture: Capture {
            stdout: 0,
            stderr: 0,
        },
        stdin: None,
        kill_on_disconnect: false,
    };
    let never = CancellationToken::new();
    let output = run_raw(request, connection.clone(), stop_handle(), never).await?;
    match output.status.code {
        Some(0) => Ok(false),
        Some(SOMETHING_LEFT) => Ok(true),
        _ => Err(errors::desktop_failed()),
    }
}
