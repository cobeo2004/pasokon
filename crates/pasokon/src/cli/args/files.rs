//! Arguments for the desktop file commands.

use clap::Args;

/// A desktop path.
#[derive(Debug, Args)]
pub struct PathArgs {
    /// The path on the desktop.
    #[arg(allow_hyphen_values = true)]
    pub path: String,
}

/// Write a desktop file.
#[derive(Debug, Args)]
pub struct WriteArgs {
    /// The path on the desktop.
    #[arg(allow_hyphen_values = true)]
    pub path: String,
    /// Content to write instead of reading stdin.
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub content: Option<String>,
}

/// Copy between this Mac and the desktop.
#[derive(Debug, Args)]
pub struct CopyArgs {
    /// The source path.
    #[arg(allow_hyphen_values = true)]
    pub from: String,
    /// The destination path.
    #[arg(allow_hyphen_values = true)]
    pub to: String,
}
