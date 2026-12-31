//! Waiting for a person to take control and hand it back.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::output;
use crate::client::{ClientError, DaemonClient};

const STATUS_WAIT_SECONDS: u32 = 45;
const STATUS_LIMIT: Duration = Duration::from_secs(180);
const PAUSE: Duration = Duration::from_secs(1);
const MAX_STATUS_RETRIES: usize = 3;

/// Sends one takeover request and keeps asking for status until control returns.
pub async fn request_human(
    client: &DaemonClient,
    args: Value,
    once: bool,
) -> Result<Value, ClientError> {
    output::stderr_line("Waiting for a person.");
    let started = Instant::now();
    let mut answer = client
        .tool("request_human_takeover", args, STATUS_LIMIT)
        .await?;
    let mut elapsed = started.elapsed();
    loop {
        if once {
            return Ok(answer);
        }
        match answer.get("state").and_then(Value::as_str) {
            Some("waiting") | Some("human_in_control") => {}
            _ => return Ok(answer),
        }
        if elapsed < PAUSE {
            tokio::time::sleep(PAUSE).await;
        }
        let started = Instant::now();
        answer = status_call(client, json!({"waitSeconds": STATUS_WAIT_SECONDS})).await?;
        elapsed = started.elapsed();
    }
}

/// Asks for takeover status once, retrying a cut status call.
pub async fn status(client: &DaemonClient, args: Value) -> Result<Value, ClientError> {
    status_call(client, args).await
}

async fn status_call(client: &DaemonClient, args: Value) -> Result<Value, ClientError> {
    // Asking for status only reads state, so asking again is harmless. A note
    // is handed out once, though: if the answer carrying a person's note was
    // the one cut off, that note is lost and will not come again.
    let mut retries = 0usize;
    loop {
        match client
            .tool("takeover_status", args.clone(), STATUS_LIMIT)
            .await
        {
            Ok(value) => return Ok(value),
            Err(error) if error.is_lost_or_timed_out() && retries < MAX_STATUS_RETRIES => {
                retries += 1;
                tokio::time::sleep(PAUSE).await;
            }
            Err(error) => return Err(error),
        }
    }
}
