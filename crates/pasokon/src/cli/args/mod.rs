//! The clap command tree for `pasokon`.

mod browser;
mod command;
mod control;
mod desktop;
mod files;

pub use browser::{
    BrowserClickArgs, BrowserEvalArgs, BrowserOpenArgs, BrowserStateArgs, BrowserTypeArgs,
};
pub use command::{Cli, Command};
pub use control::{ExecArgs, RequestHumanTakeoverArgs, TakeoverStatusArgs};
pub use desktop::{
    ClickArgs, DragArgs, LaunchAppArgs, MoveMouseArgs, PressKeyArgs, ScreenshotArgs, ScrollArgs,
    SetWindowFrameArgs, TypeTextArgs, WindowIdArgs,
};
pub use files::{CopyArgs, PathArgs, WriteArgs};
