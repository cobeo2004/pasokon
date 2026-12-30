use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

const USAGE: &str =
    "usage: pasokon [--version] | pasokon daemon --stdio-parent [--data-dir <path>]";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.split_first() {
        Some((first, rest)) if first == "--version" && rest.is_empty() => {
            let line = format!("pasokon {}\n", env!("CARGO_PKG_VERSION"));
            let mut out = std::io::stdout().lock();
            if out.write_all(line.as_bytes()).is_ok() && out.flush().is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Some((first, rest)) if first == "daemon" => {
            pasokon::daemon::process::run_daemon(rest.to_vec())
        }
        _ => {
            let mut err = std::io::stderr().lock();
            let _ = writeln!(err, "{USAGE}");
            ExitCode::from(2)
        }
    }
}
