//! Command-line arguments for `pasokon daemon`.

use std::ffi::OsString;
use std::path::PathBuf;

/// The usage line printed for bad daemon arguments.
pub const USAGE: &str = "usage: pasokon daemon --stdio-parent [--data-dir <path>]";

/// The parsed arguments of `pasokon daemon`.
pub struct DaemonArgs {
    pub data_dir: Option<PathBuf>,
}

/// Parses the arguments after `daemon`.
pub fn parse(args: &[OsString]) -> Result<DaemonArgs, ()> {
    let mut stdio_parent = false;
    let mut data_dir = None;
    let mut index = 0;
    while index < args.len() {
        let arg = match args.get(index).and_then(|value| value.to_str()) {
            Some(arg) => arg,
            None => return Err(()),
        };
        match arg {
            "--stdio-parent" => {
                if stdio_parent {
                    return Err(());
                }
                stdio_parent = true;
                index += 1;
            }
            "--data-dir" => {
                if data_dir.is_some() {
                    return Err(());
                }
                let value = args.get(index + 1).ok_or(())?;
                data_dir = Some(PathBuf::from(value));
                index += 2;
            }
            _ => return Err(()),
        }
    }
    if !stdio_parent {
        return Err(());
    }
    Ok(DaemonArgs { data_dir })
}
