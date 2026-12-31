//! Reading the last lines of a Space's own container console.

use std::time::Duration;

use bollard::query_parameters::LogsOptionsBuilder;
use futures_util::StreamExt;
use pasokon_core::{CoreError, ErrorCode, SpaceId};

use crate::backend::types::SpaceLogs;

use super::errors::from_docker;
use super::{engine, list, owned};

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BYTES: usize = 256 * 1024;
const MAX_LINES: usize = 200;
const MAX_CHARS: usize = 2_000;

pub(crate) async fn logs(home_tag: &str, id: SpaceId) -> Result<SpaceLogs, CoreError> {
    match tokio::time::timeout(TIMEOUT, fetch(home_tag, id)).await {
        Ok(result) => result,
        Err(_) => Err(CoreError::new(
            ErrorCode::BackendFailed,
            "The operation timed out.",
        )),
    }
}

async fn fetch(home_tag: &str, id: SpaceId) -> Result<SpaceLogs, CoreError> {
    let docker = engine::connect().await?;
    let rows = list::fetch_our_rows(&docker, home_tag).await?;
    let full_id = owned::find_one(&rows, &id.container_name(), home_tag)?;
    let options = LogsOptionsBuilder::default()
        .follow(false)
        .stdout(true)
        .stderr(true)
        .tail("201")
        .build();
    let mut stream = Box::pin(docker.logs(&full_id, Some(options)));
    let mut bytes = Vec::new();
    let mut cut = false;
    while let Some(chunk) = stream.next().await {
        let output = chunk.map_err(|error| from_docker(&error))?;
        let data: &[u8] = output.as_ref();
        bytes.extend_from_slice(data);
        if bytes.len() > MAX_BYTES {
            let excess = bytes.len() - MAX_BYTES;
            bytes.drain(..excess);
            cut = true;
        }
    }
    Ok(last_lines(&bytes, cut))
}

/// Turns raw console bytes into the last cleaned lines shown in the panel.
///
/// `cut` says the front of the buffer was dropped, so the first line may be a half line.
pub fn last_lines(bytes: &[u8], cut: bool) -> SpaceLogs {
    let bytes = if cut {
        match bytes.iter().position(|byte| *byte == b'\n') {
            Some(index) => &bytes[index + 1..],
            None => bytes,
        }
    } else {
        bytes
    };
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<String> = text.lines().map(clean_line).collect();
    let truncated = cut || lines.len() > MAX_LINES;
    if lines.len() > MAX_LINES {
        let start = lines.len() - MAX_LINES;
        lines.drain(..start);
    }
    SpaceLogs { lines, truncated }
}

fn clean_line(line: &str) -> String {
    let stripped = strip_csi(line);
    let cleaned: String = stripped.chars().filter(|ch| keep_char(*ch)).collect();
    if cleaned.chars().count() > MAX_CHARS {
        let mut short: String = cleaned.chars().take(MAX_CHARS).collect();
        short.push('…');
        short
    } else {
        cleaned
    }
}

fn keep_char(ch: char) -> bool {
    if ch == '\t' {
        return true;
    }
    if matches!(
        ch,
        '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    ) {
        return false;
    }
    !ch.is_control()
}

fn strip_csi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut index = 0;
    while index < line.len() {
        let rest = &line[index..];
        let Some(ch) = rest.chars().next() else {
            break;
        };
        if ch == '\u{1b}' && rest.starts_with("\u{1b}[") {
            let body = &rest[2..];
            let end = body
                .char_indices()
                .find(|(_, c)| ('@'..='~').contains(c))
                .map(|(offset, c)| offset + c.len_utf8());
            match end {
                Some(length) => {
                    index += 2 + length;
                    continue;
                }
                None => {
                    out.push_str(rest);
                    break;
                }
            }
        }
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}
