//! Raw file output and screenshot files.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use serde_json::{Value, json};

use super::print::bad_answer;
use crate::client::ClientError;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Decodes an `fs-read` result into the file's exact bytes.
pub fn fs_read_bytes(result: &Value) -> Result<Vec<u8>, ClientError> {
    let content = result
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(bad_answer)?;
    let encoding = result
        .get("encoding")
        .and_then(Value::as_str)
        .ok_or_else(bad_answer)?;
    match encoding {
        "utf8" => Ok(content.as_bytes().to_vec()),
        "base64" => base64::engine::general_purpose::STANDARD
            .decode(content.as_bytes())
            .map_err(|_| bad_answer()),
        _ => Err(bad_answer()),
    }
}

/// Saves the screenshot image beside the target with mode 0600 and renames it.
pub fn screenshot_save(result: &Value, output: &Path) -> Result<u64, ClientError> {
    let image = result
        .get("image")
        .and_then(Value::as_str)
        .ok_or_else(bad_answer)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(image.as_bytes())
        .map_err(|_| bad_answer())?;
    let parent = match output.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    for _ in 0..32 {
        let number = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(".pasokon-shot-{}-{number}.tmp", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        match options.open(&temp) {
            Ok(mut file) => {
                let written = file.write_all(&bytes).and_then(|()| file.flush());
                let written = written
                    .and_then(|()| file.set_permissions(std::fs::Permissions::from_mode(0o600)));
                drop(file);
                if written.is_err() {
                    let _ = std::fs::remove_file(&temp);
                    return Err(save_failed());
                }
                if std::fs::rename(&temp, output).is_err() {
                    let _ = std::fs::remove_file(&temp);
                    return Err(save_failed());
                }
                return Ok(bytes.len() as u64);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(save_failed()),
        }
    }
    Err(save_failed())
}

/// Builds the `--json --output` screenshot answer without the image bytes.
pub fn screenshot_json(result: &Value, output: &Path) -> Value {
    json!({
        "path": output.to_string_lossy(),
        "mimeType": result.get("mimeType").cloned().unwrap_or(Value::Null),
        "width": result.get("width").cloned().unwrap_or(Value::Null),
        "height": result.get("height").cloned().unwrap_or(Value::Null),
    })
}

/// Formats the human screenshot line with its path and size.
pub fn screenshot_line(output: &Path, size: u64) -> String {
    format!("{} ({} bytes)\n", output.display(), size)
}

fn save_failed() -> ClientError {
    ClientError::new("backend_failed", "The screenshot could not be saved.")
}

static NEXT_PICTURE: AtomicU64 = AtomicU64::new(0);

/// Checks that an output folder exists and is a folder.
pub fn check_out_dir(dir: &Path) -> Result<(), ClientError> {
    match std::fs::metadata(dir) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(ClientError::new(
            "invalid_input",
            "The output path is not a folder.",
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(ClientError::new(
            "invalid_input",
            "The output folder does not exist.",
        )),
        Err(_) => Err(ClientError::new(
            "invalid_input",
            "The output folder could not be read.",
        )),
    }
}

/// Saves one picture under the next free `pasokon-<n>.jpg` name.
pub fn save_picture(dir: &Path, bytes: &[u8]) -> Result<std::path::PathBuf, ()> {
    let target = reserve_name(dir)?;
    for _ in 0..32 {
        let number = NEXT_PICTURE.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!(".pasokon-pic-{}-{number}.tmp", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        match options.open(&temp) {
            Ok(mut file) => {
                let written = file
                    .write_all(bytes)
                    .and_then(|()| file.flush())
                    .and_then(|()| file.set_permissions(std::fs::Permissions::from_mode(0o600)));
                drop(file);
                if written.is_err() {
                    let _ = std::fs::remove_file(&temp);
                    let _ = std::fs::remove_file(&target);
                    return Err(());
                }
                if std::fs::rename(&temp, &target).is_err() {
                    let _ = std::fs::remove_file(&temp);
                    let _ = std::fs::remove_file(&target);
                    return Err(());
                }
                return Ok(target);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                let _ = std::fs::remove_file(&target);
                return Err(());
            }
        }
    }
    let _ = std::fs::remove_file(&target);
    Err(())
}

fn reserve_name(dir: &Path) -> Result<std::path::PathBuf, ()> {
    let mut number = 1u64;
    loop {
        let candidate = dir.join(format!("pasokon-{number}.jpg"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        match options.open(&candidate) {
            Ok(file) => {
                drop(file);
                return Ok(candidate);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                number = match number.checked_add(1) {
                    Some(next) => next,
                    None => return Err(()),
                };
            }
            Err(_) => return Err(()),
        }
    }
}
