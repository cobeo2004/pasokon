//! The clap command tree for `pasokon`.

mod browser;
mod command;
mod control;
mod desktop;
mod files;
mod mcp;
mod project;
mod run;
mod tools;

pub use browser::{
    BrowserClickArgs, BrowserEvalArgs, BrowserOpenArgs, BrowserStateArgs, BrowserTypeArgs,
};
pub use command::{Cli, Command, ToolCommand};
pub use control::{ExecArgs, RequestHumanTakeoverArgs, TakeoverStatusArgs};
pub use desktop::{
    ClickArgs, DragArgs, LaunchAppArgs, MoveMouseArgs, PressKeyArgs, ScreenshotArgs, ScrollArgs,
    SetWindowFrameArgs, TypeTextArgs, WindowIdArgs,
};
pub use files::{CopyArgs, PathArgs, WriteArgs};
pub use mcp::McpArgs;
pub use project::ProjectCommand;
pub use run::RunArgs;
pub use tools::{ToolsArgs, ToolsCommand};
