//! The top-level clap parser and command list.

use clap::{Parser, Subcommand};

use super::McpArgs;
use super::browser::{
    BrowserClickArgs, BrowserEvalArgs, BrowserOpenArgs, BrowserStateArgs, BrowserTypeArgs,
};
use super::control::{ExecArgs, RequestHumanTakeoverArgs, TakeoverStatusArgs};
use super::desktop::{
    ClickArgs, DragArgs, FocusWindowArgs, LaunchAppArgs, MoveMouseArgs, PressKeyArgs,
    ScreenshotArgs, ScrollArgs, SetWindowFrameArgs, TypeTextArgs, WindowIdArgs,
};
use super::files::{CopyArgs, PathArgs, WriteArgs};
use super::project::ProjectArgs;
use super::run::RunArgs;
use super::tools::ToolsArgs;

/// Drive the desktop of an Orca workspace Space.
#[derive(Parser)]
#[command(
    name = "pasokon",
    about = "Drive the desktop of an Orca workspace Space.",
    disable_version_flag = true,
    arg_required_else_help = true,
    allow_negative_numbers = true
)]
pub struct Cli {
    /// Space id to use instead of the environment or current folder.
    #[arg(long, global = true, value_name = "ID")]
    pub space: Option<String>,
    /// Print exactly one line of JSON on stdout.
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

/// The pasokon commands.
#[derive(Subcommand)]
pub enum Command {
    /// The pasokon tool commands, one for each daemon tool.
    #[command(flatten)]
    Tool(ToolCommand),
    /// List, search or describe the daemon tools.
    #[command(name = "tools")]
    Tools(ToolsArgs),
    /// Run a JavaScript file, stdin or -e script; other programs of this user can see arguments, so put secrets in a file or stdin.
    #[command(name = "run")]
    Run(RunArgs),
    /// Copy the workspace's project into /workspace on the desktop.
    #[command(name = "project")]
    Project(ProjectArgs),
    /// Run the MCP server over stdin and stdout.
    #[command(name = "mcp")]
    Mcp(McpArgs),
    /// Check what pasokon needs on this Mac.
    #[command(name = "doctor", about = "Check what pasokon needs on this Mac.")]
    Doctor,
    #[command(name = "script-worker", hide = true)]
    ScriptWorker,
}

/// The pasokon commands, one for each daemon tool.
#[derive(Subcommand)]
pub enum ToolCommand {
    /// List the Spaces.
    #[command(name = "space-list")]
    SpaceList,
    /// Show one Space's name, workspace, status and control.
    #[command(name = "space-info")]
    SpaceInfo,
    /// Ask a person for control, showing the reason; other programs of this user can see arguments, so secrets go through stdin, and if this command is killed the request stays and takeover-status picks it up.
    #[command(name = "request-human-takeover")]
    RequestHumanTakeover(RequestHumanTakeoverArgs),
    /// Wait for a person to take or hand back control.
    #[command(name = "takeover-status")]
    TakeoverStatus(TakeoverStatusArgs),
    /// Read the desktop screen size.
    #[command(name = "get-screen-size")]
    GetScreenSize,
    /// Save a screenshot of the desktop.
    #[command(name = "screenshot")]
    Screenshot(ScreenshotArgs),
    /// Read the screen size, cursor position and windows of the desktop.
    #[command(name = "get-desktop-state")]
    GetDesktopState,
    /// List the desktop windows.
    #[command(name = "list-windows")]
    ListWindows,
    /// List the installed and running desktop applications.
    #[command(name = "list-apps")]
    ListApps,
    /// Read the accessibility tree of a window.
    #[command(name = "get-accessibility-tree")]
    GetAccessibilityTree(WindowIdArgs),
    /// Focus a window.
    #[command(name = "focus-window")]
    FocusWindow(FocusWindowArgs),
    /// Move and resize a window.
    #[command(name = "set-window-frame")]
    SetWindowFrame(SetWindowFrameArgs),
    /// Launch an application on the desktop.
    #[command(name = "launch-app")]
    LaunchApp(LaunchAppArgs),
    /// Click at a point on the desktop.
    #[command(name = "click")]
    Click(ClickArgs),
    /// Move the pointer to a point on the desktop.
    #[command(name = "move-mouse")]
    MoveMouse(MoveMouseArgs),
    /// Drag from one point to another on the desktop.
    #[command(name = "drag")]
    Drag(DragArgs),
    /// Scroll at a point on the desktop.
    #[command(name = "scroll")]
    Scroll(ScrollArgs),
    /// Type text on the desktop; other programs of this user can see arguments, so secrets go through stdin. Put -- before text that looks like an option, such as -h.
    #[command(name = "type-text")]
    TypeText(TypeTextArgs),
    /// Press a key on the desktop. Put -- before text that looks like an option, such as -h.
    #[command(name = "press-key")]
    PressKey(PressKeyArgs),
    /// Run a shell command on the desktop and print its output; other programs of this user can see arguments, so secrets go through stdin.
    #[command(name = "exec")]
    Exec(ExecArgs),
    /// Open a page in the browser; other programs of this user can see arguments.
    #[command(name = "browser-open")]
    BrowserOpen(BrowserOpenArgs),
    /// Show the browser tabs and the current page.
    #[command(name = "browser-state")]
    BrowserState(BrowserStateArgs),
    /// Click a page control or point.
    #[command(name = "browser-click")]
    BrowserClick(BrowserClickArgs),
    /// Type into a page field, or - to read text from stdin; other programs of this user can see arguments, so secrets go through stdin.
    #[command(name = "browser-type")]
    BrowserType(BrowserTypeArgs),
    /// Run a script in a page, or - to read it from stdin; other programs of this user can see arguments, so secrets go through stdin.
    #[command(name = "browser-eval")]
    BrowserEval(BrowserEvalArgs),
    /// Read a desktop file and write its bytes to stdout.
    #[command(name = "fs-read")]
    FsRead(PathArgs),
    /// List one level of a desktop folder.
    #[command(name = "fs-list")]
    FsList(PathArgs),
    /// Write a desktop file from stdin or --content; other programs of this user can see arguments, so secrets go through stdin.
    #[command(name = "fs-write")]
    FsWrite(WriteArgs),
    /// Copy a file from this Mac into the desktop.
    #[command(name = "fs-copy-in")]
    FsCopyIn(CopyArgs),
    /// Copy a file from the desktop to this Mac.
    #[command(name = "fs-copy-out")]
    FsCopyOut(CopyArgs),
}
