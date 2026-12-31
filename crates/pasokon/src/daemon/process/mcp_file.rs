//! Writing the 0600 `mcp.json` file that tells `pasokon mcp` which tools to show.

use std::path::Path;

use pasokon_core::{CoreError, ErrorCode};
use serde::Serialize;

use crate::daemon::atomic_file;
use crate::mcp::Mode;

const FILE_NAME: &str = "mcp.json";

/// Reads one of the two exact mode words.
pub(crate) fn parse(word: &str) -> Option<Mode> {
    match word {
        "codemode" => Some(Mode::CodeMode),
        "direct" => Some(Mode::Direct),
        _ => None,
    }
}

/// Returns the exact word for a mode.
pub(crate) fn word(mode: Mode) -> &'static str {
    match mode {
        Mode::CodeMode => "codemode",
        Mode::Direct => "direct",
    }
}

#[derive(Serialize)]
struct ModeFile<'a> {
    mode: &'a str,
}

/// Writes `mcp.json` atomically with mode 0600.
pub(crate) fn write(dir: &Path, mode: Mode) -> Result<(), CoreError> {
    let json = serde_json::to_vec(&ModeFile { mode: word(mode) }).map_err(|_| write_failed())?;
    atomic_file::write(dir, FILE_NAME, &json).map_err(|_| write_failed())
}

fn write_failed() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The MCP mode could not be written.",
    )
}

#[cfg(test)]
mod tests {
    use super::write;
    use crate::mcp::Mode;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_folder_that_cannot_be_written_is_an_error() {
        let temp = match tempfile::tempdir() {
            Ok(temp) => temp,
            Err(_) => return,
        };
        let locked = temp.path().join("locked");
        if std::fs::create_dir(&locked).is_err() {
            return;
        }
        if std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).is_err() {
            return;
        }
        let result = write(&locked, Mode::Direct);
        let _ = std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700));
        assert!(result.is_err());
    }
}
