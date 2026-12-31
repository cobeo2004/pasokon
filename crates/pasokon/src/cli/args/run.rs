//! Arguments for `pasokon run`.

use std::path::PathBuf;

use clap::Args;

/// Run a script file, stdin or -e text in the pasokon engine; other programs of this user can see arguments, so put secrets in a file or stdin.
#[derive(Args)]
#[command(after_help = "Example:\n  pasokon run -e 'return await pasokon.spaceInfo()'")]
pub struct RunArgs {
    /// The script file to run, or - to read it from stdin.
    #[arg(value_name = "FILE")]
    pub file: Option<String>,
    /// The script text to run.
    #[arg(short = 'e', value_name = "SCRIPT", allow_hyphen_values = true)]
    pub script: Option<String>,
    /// How many seconds the script may run, 1 to 300, default 60.
    #[arg(long, value_name = "SECONDS", allow_hyphen_values = true)]
    pub timeout: Option<u64>,
    /// Save attached pictures as pasokon-<n>.jpg in this folder.
    #[arg(long, value_name = "DIR")]
    pub out_dir: Option<PathBuf>,
}
