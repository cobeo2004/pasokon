//! Text and file content from an argument or stdin.

use std::io::{IsTerminal, Read};

use base64::Engine as _;

use crate::client::ClientError;

/// The most text another command may take from stdin.
pub const TEXT_LIMIT: usize = 256 * 1024;
/// The most content `fs-write` may take from stdin.
pub const WRITE_LIMIT: usize = 1024 * 1024;

/// Why input could not be read.
pub enum InputError {
    /// Content is needed but stdin is a terminal.
    Terminal,
    /// A fixed client error such as too large or not UTF-8.
    Client(ClientError),
}

/// How `fs-write` content is sent to the daemon.
pub enum WriteContent {
    /// UTF-8 text.
    Text(String),
    /// Standard base64 of bytes that are not UTF-8.
    Binary(String),
}

/// Reads text from an argument, or from stdin when the argument is `-`.
pub fn text(value: &str) -> Result<String, InputError> {
    if value == "-" {
        stdin_text(TEXT_LIMIT)
    } else {
        Ok(value.to_string())
    }
}

/// Reads `fs-write` content from `--content` or stdin.
pub fn write_content(content: Option<&str>) -> Result<WriteContent, InputError> {
    let Some(content) = content else {
        let bytes = stdin_bytes(WRITE_LIMIT)?;
        return Ok(match String::from_utf8(bytes) {
            Ok(text) => WriteContent::Text(text),
            Err(error) => WriteContent::Binary(
                base64::engine::general_purpose::STANDARD.encode(error.into_bytes()),
            ),
        });
    };
    Ok(WriteContent::Text(content.to_string()))
}

fn stdin_text(limit: usize) -> Result<String, InputError> {
    let bytes = stdin_bytes(limit)?;
    String::from_utf8(bytes).map_err(|_| {
        InputError::Client(ClientError::new("invalid_input", "The input is not valid."))
    })
}

fn stdin_bytes(limit: usize) -> Result<Vec<u8>, InputError> {
    if std::io::stdin().is_terminal() {
        return Err(InputError::Terminal);
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| {
            InputError::Client(ClientError::new(
                "invalid_input",
                "The input could not be read.",
            ))
        })?;
    if bytes.len() > limit {
        return Err(InputError::Client(ClientError::new(
            "file_too_large",
            "The input is too large.",
        )));
    }
    Ok(bytes)
}
