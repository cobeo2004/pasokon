//! Arguments for `pasokon tools list`, `search` and `describe`.

use clap::{Args, Subcommand};

/// List, search or describe the daemon tools.
#[derive(Args)]
pub struct ToolsArgs {
    #[command(subcommand)]
    pub command: ToolsCommand,
}

/// What to do with the tool catalog.
#[derive(Subcommand)]
pub enum ToolsCommand {
    /// List every tool by category.
    List,
    /// Search for tools by words.
    Search(ToolsSearchArgs),
    /// Show one tool's signature and schema.
    Describe(ToolsDescribeArgs),
}

/// Arguments for `pasokon tools search`.
#[derive(Args)]
pub struct ToolsSearchArgs {
    /// Words to search for; none lists every tool.
    pub words: Vec<String>,
    /// Limit the search to one category.
    #[arg(long, value_name = "NAME")]
    pub category: Option<String>,
    /// Include each tool's JSON schema.
    #[arg(long)]
    pub schema: bool,
}

/// Arguments for `pasokon tools describe`.
#[derive(Args)]
pub struct ToolsDescribeArgs {
    /// The tool name.
    pub name: String,
}
