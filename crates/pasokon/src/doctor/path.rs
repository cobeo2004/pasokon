//! Finds which `pasokon` program the terminal's PATH will start.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::os::unix::fs::{MetadataExt, PermissionsExt};

use super::checks::Check;

pub(super) fn check() -> Check {
    let Some(found) = env::var_os("PATH").and_then(|path| first_program(&path)) else {
        return Check::failed(
            "path",
            "pasokon on PATH",
            "Your terminal can't find the pasokon command.",
        );
    };
    let ours = env::current_exe()
        .ok()
        .and_then(|path| fs::metadata(path).ok());
    match ours {
        Some(ours) if ours.dev() == found.dev() && ours.ino() == found.ino() => {
            Check::ok("path", "pasokon on PATH")
        }
        _ => Check::failed(
            "path",
            "pasokon on PATH",
            "Your terminal finds another pasokon program first.",
        ),
    }
}

fn first_program(path_var: &OsStr) -> Option<Metadata> {
    for folder in env::split_paths(path_var) {
        if !folder.is_absolute() {
            continue;
        }
        let Ok(metadata) = fs::metadata(folder.join("pasokon")) else {
            continue;
        };
        if metadata.is_file() && metadata.permissions().mode() & 0o111 != 0 {
            return Some(metadata);
        }
    }
    None
}
