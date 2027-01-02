//! Arguments for the project commands.

use clap::{Args, Subcommand};

/// The project commands.
#[derive(Args)]
pub struct ProjectArgs {
    /// What to do with the project.
    #[command(subcommand)]
    pub command: ProjectCommand,
}

/// The project subcommands.
#[derive(Subcommand)]
pub enum ProjectCommand {
    /// Copy the workspace's project into /workspace on the desktop; secret files are left out
    #[command(name = "sync")]
    Sync,
    /// Copy the project, run its setup commands and start its server
    #[command(name = "setup")]
    Setup,
    /// Start the project's server and wait until it answers
    #[command(name = "start")]
    Start,
    /// Show the project manifest, its server, its output and the open Mac port
    #[command(name = "status")]
    Status,
    /// Stop the project's server
    #[command(name = "stop")]
    Stop,
}
