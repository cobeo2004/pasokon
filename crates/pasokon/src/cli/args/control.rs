//! Arguments for exec, takeover and the other control commands.

use clap::Args;

/// Run a shell command.
#[derive(Debug, Args)]
pub struct ExecArgs {
    /// The desktop folder to run in.
    #[arg(long, value_name = "PATH")]
    pub cwd: Option<String>,
    /// How many seconds the command may run.
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub timeout_seconds: Option<u32>,
    /// The shell command, or - to read it from stdin.
    #[arg(allow_hyphen_values = true)]
    pub command: String,
}

/// Ask a person for control.
#[derive(Debug, Args)]
pub struct RequestHumanTakeoverArgs {
    /// Why a person is needed, or - to read it from stdin.
    #[arg(allow_hyphen_values = true)]
    pub reason: String,
    /// How many seconds the request stays open.
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub timeout_seconds: Option<u32>,
    /// Stop after the first answer instead of waiting.
    #[arg(long)]
    pub once: bool,
}

/// Wait for a person.
#[derive(Debug, Args)]
pub struct TakeoverStatusArgs {
    /// How many seconds to wait for a change.
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub wait_seconds: Option<u32>,
}
