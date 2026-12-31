//! Building one tool request for a parsed command.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Map, Value};

use super::super::args::{Cli, Command};
use super::super::input::{self, InputError};
use super::{browser, control, desktop, files};
use crate::client::ClientError;

const DEFAULT_LIMIT: Duration = Duration::from_secs(180);

/// What the CLI does with a successful result.
pub enum Action {
    /// Print the result.
    Simple,
    /// Print the raw bytes of an `fs-read` result.
    FsRead,
    /// Write the command streams and exit like the command.
    Exec,
    /// Print a browser script result and exit 1 when the script threw.
    Eval,
    /// Save a screenshot, or print its JSON.
    Screenshot {
        /// The output file, when given.
        output: Option<PathBuf>,
    },
    /// Ask a person and wait for control to come back.
    RequestHumanTakeover {
        /// Stop after the first answer.
        once: bool,
    },
    /// Ask for takeover status, retrying a cut status call.
    TakeoverStatus,
}

/// A prepared tool call.
pub struct Prepared {
    /// What to do with the result.
    pub action: Action,
    /// The daemon tool name.
    pub tool: &'static str,
    /// The tool arguments.
    pub args: Value,
    /// The time limit for the call.
    pub limit: Duration,
}

/// Why a command could not be prepared.
pub enum PrepareError {
    /// Bad usage, printed with clap's text and exit 2.
    Usage(String),
    /// A fixed error with a code and message.
    Error(ClientError),
}

/// Builds the tool call for a parsed command and reads any needed stdin.
pub fn prepare(cli: &Cli) -> Result<Prepared, PrepareError> {
    let limit = DEFAULT_LIMIT;
    match &cli.command {
        Command::SpaceList => Ok(simple("space_list", object(Vec::new()), limit)),
        Command::SpaceInfo => Ok(simple("space_info", object(Vec::new()), limit)),
        Command::GetScreenSize => Ok(simple("get_screen_size", object(Vec::new()), limit)),
        Command::GetDesktopState => Ok(simple("get_desktop_state", object(Vec::new()), limit)),
        Command::ListWindows => Ok(simple("list_windows", object(Vec::new()), limit)),
        Command::ListApps => Ok(simple("list_apps", object(Vec::new()), limit)),
        Command::GetAccessibilityTree(args) => {
            desktop::window_args("get_accessibility_tree", args, limit)
        }
        Command::FocusWindow(args) => desktop::window_args("focus_window", args, limit),
        Command::SetWindowFrame(args) => desktop::frame_args(args, limit),
        Command::LaunchApp(args) => desktop::launch_args(args, limit),
        Command::Screenshot(args) => desktop::screenshot_args(args, cli.json, limit),
        Command::Click(args) => desktop::click_args(args, limit),
        Command::MoveMouse(args) => desktop::move_args(args, limit),
        Command::Drag(args) => desktop::drag_args(args, limit),
        Command::Scroll(args) => desktop::scroll_args(args, limit),
        Command::TypeText(args) => desktop::type_args(args, limit),
        Command::PressKey(args) => desktop::press_args(args, limit),
        Command::Exec(args) => control::exec_args(args),
        Command::BrowserOpen(args) => browser::open_args(args, limit),
        Command::BrowserState(args) => browser::state_args(args, limit),
        Command::BrowserClick(args) => browser::click_args(args, limit),
        Command::BrowserType(args) => browser::type_args(args, limit),
        Command::BrowserEval(args) => browser::eval_args(args, limit),
        Command::FsRead(args) => files::read_args(args, limit),
        Command::FsList(args) => files::list_args(args, limit),
        Command::FsWrite(args) => files::write_args(args, limit),
        Command::FsCopyIn(args) => files::copy_in_args(args, limit),
        Command::FsCopyOut(args) => files::copy_out_args(args, limit),
        Command::RequestHumanTakeover(args) => control::request_args(args, limit),
        Command::TakeoverStatus(args) => control::status_args(args, limit),
    }
}

pub(super) fn simple(tool: &'static str, args: Value, limit: Duration) -> Prepared {
    Prepared {
        action: Action::Simple,
        tool,
        args,
        limit,
    }
}

pub(super) fn with_action(mut prepared: Prepared, action: Action) -> Prepared {
    prepared.action = action;
    prepared
}

pub(super) fn object(entries: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    Value::Object(map)
}

pub(super) fn with(
    entries: &mut Vec<(&'static str, Value)>,
    key: &'static str,
    value: Option<Value>,
) {
    if let Some(value) = value {
        entries.push((key, value));
    }
}

pub(super) fn map_input(error: InputError) -> PrepareError {
    match error {
        InputError::Terminal => {
            PrepareError::Usage("content is needed on stdin, but stdin is a terminal".to_string())
        }
        InputError::Client(error) => PrepareError::Error(error),
    }
}

pub(super) fn read_text(value: &str) -> Result<String, PrepareError> {
    input::text(value).map_err(map_input)
}
