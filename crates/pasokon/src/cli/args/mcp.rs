//! Arguments for `pasokon mcp`.

use clap::{Args, ValueEnum};

/// Run the MCP server over stdin and stdout.
#[derive(Args)]
pub struct McpArgs {
    /// Which tools the server shows; reads mcp.json when left out.
    #[arg(long, value_enum)]
    pub mode: Option<McpMode>,
}

/// The MCP server mode.
#[derive(Clone, Copy, ValueEnum)]
pub enum McpMode {
    /// Show search and execute only.
    Codemode,
    /// Show every tool by itself.
    Direct,
}

impl From<McpMode> for crate::mcp::Mode {
    fn from(mode: McpMode) -> Self {
        match mode {
            McpMode::Codemode => crate::mcp::Mode::CodeMode,
            McpMode::Direct => crate::mcp::Mode::Direct,
        }
    }
}
