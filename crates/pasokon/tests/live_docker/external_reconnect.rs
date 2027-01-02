//! The hand-back Chrome check: a dropped media socket reconnects with a new
//! ticket, a held key stops, and typing reaches the computer without a click.

use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon_core::SpaceId;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::tools::op;
use crate::viewer_support::wait_entry;

use super::{ChromeRun, assert_chrome_ok, last_entry, start_chrome, wait_entry_longer_than};

const TYPED_LINE: &str = "reconnect";
const LINE_WAIT: Duration = Duration::from_secs(15);

pub(super) async fn run_chrome(
    port: u16,
    operator: &str,
    id: SpaceId,
    epoch: u64,
    url: &str,
    script: &std::path::Path,
    raw: &SpacesdClient,
) {
    let before = last_entry(raw).await;
    let Some((mut run, first)) = start_chrome(script, url, "hand-back").await else {
        return;
    };
    match drive(&mut run, first, raw, &before).await {
        Ok(()) => {}
        Err(error) => fail(run, error).await,
    }
    let hand_back = op(
        port,
        operator,
        "POST",
        &format!("/v1/operator/spaces/{id}/hand-back"),
        json!({"epoch": epoch, "note": ""}),
    )
    .await;
    assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
    assert_chrome_ok(run, String::new(), "hand back").await;
}

async fn drive(
    run: &mut ChromeRun,
    first: String,
    raw: &SpacesdClient,
    before: &str,
) -> Result<(), String> {
    if first != "HELD" {
        return Err(format!("Chrome script said {first:?}, expected \"HELD\""));
    }
    wait_entry_longer_than(raw, before).await;
    say(run, "close").await?;
    expect_line(run, "CLOSED").await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let stable = last_entry(raw).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let later = last_entry(raw).await;
    if stable != later {
        return Err("a held key kept repeating after the media socket closed".to_string());
    }
    say(run, "release").await?;
    expect_line(run, "TYPED").await?;
    wait_entry(raw, &format!("{stable}{TYPED_LINE}")).await;
    expect_line(run, "STREAMING").await?;
    Ok(())
}

async fn say(run: &mut ChromeRun, line: &str) -> Result<(), String> {
    let stdin = run
        .child
        .stdin
        .as_mut()
        .ok_or_else(|| "the Chrome script has no stdin".to_string())?;
    let mut bytes = line.as_bytes().to_vec();
    bytes.push(b'\n');
    stdin
        .write_all(&bytes)
        .await
        .map_err(|_| "could not answer the Chrome script".to_string())?;
    stdin
        .flush()
        .await
        .map_err(|_| "could not answer the Chrome script".to_string())
}

async fn expect_line(run: &mut ChromeRun, expected: &str) -> Result<(), String> {
    let line = tokio::time::timeout(LINE_WAIT, run.lines.next_line())
        .await
        .map_err(|_| format!("the Chrome script did not say {expected} in time"))?
        .map_err(|_| "could not read the Chrome script".to_string())?;
    match line {
        Some(line) if line == expected => Ok(()),
        Some(line) => Err(format!(
            "Chrome script said {line:?}, expected {expected:?}"
        )),
        None => Err(format!("the Chrome script ended before {expected}")),
    }
}

async fn fail(run: ChromeRun, error: String) -> ! {
    let ChromeRun {
        mut child,
        mut lines,
        stderr,
    } = run;
    let tail = tokio::time::timeout(Duration::from_secs(20), async {
        let mut tail = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            tail.push_str(&line);
            tail.push('\n');
        }
        tail
    })
    .await
    .unwrap_or_default();
    if tokio::time::timeout(Duration::from_secs(20), child.wait())
        .await
        .is_err()
    {
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
    let stderr = tokio::time::timeout(Duration::from_secs(5), stderr)
        .await
        .ok()
        .and_then(|joined| joined.ok())
        .unwrap_or_default();
    panic!("hand back Chrome page check failed: {error}; stdout {tail:?} stderr {stderr:?}");
}
