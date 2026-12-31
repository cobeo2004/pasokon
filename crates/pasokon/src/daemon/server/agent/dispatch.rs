//! The single tool-name dispatch table.

use pasokon_core::{CoreError, ErrorCode};
use serde_json::Value;

use super::request::SpaceSpec;
use super::spaces;
use super::takeover;
use crate::daemon::desktop::Call;
use crate::daemon::desktop::browser;
use crate::daemon::desktop::command;
use crate::daemon::desktop::files;
use crate::daemon::desktop::input::{keyboard, pointer};
use crate::daemon::desktop::look::{apps, screen, tree, windows};
use crate::daemon::desktop::manage::{arrange, launch};

const UNKNOWN_TOOL: &str = "There is no such tool.";

pub(crate) fn unknown_tool() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, UNKNOWN_TOOL)
}

pub(crate) fn is_unknown_tool(error: &CoreError) -> bool {
    error.code == ErrorCode::InvalidInput && error.message == UNKNOWN_TOOL
}

pub(crate) async fn run(
    call: &Call,
    name: &str,
    space: &SpaceSpec,
    args: Value,
) -> Result<Value, CoreError> {
    match name {
        "space_list" => spaces::space_list(call, space, args).await,
        "space_info" => spaces::space_info(call, space, args).await,
        "request_human_takeover" => takeover::request_human_takeover(call, space, args).await,
        "takeover_status" => takeover::takeover_status(call, space, args).await,
        "get_screen_size" => screen::get_screen_size(call, space, args).await,
        "screenshot" => screen::screenshot(call, space, args).await,
        "get_desktop_state" => screen::get_desktop_state(call, space, args).await,
        "list_windows" => windows::list_windows(call, space, args).await,
        "list_apps" => apps::list_apps(call, space, args).await,
        "get_accessibility_tree" => tree::get_accessibility_tree(call, space, args).await,
        "launch_app" => launch::launch_app(call, space, args).await,
        "focus_window" => arrange::focus_window(call, space, args).await,
        "set_window_frame" => arrange::set_window_frame(call, space, args).await,
        "click" => pointer::click(call, space, args).await,
        "move_mouse" => pointer::move_mouse(call, space, args).await,
        "drag" => pointer::drag(call, space, args).await,
        "scroll" => pointer::scroll(call, space, args).await,
        "type_text" => keyboard::type_text(call, space, args).await,
        "press_key" => keyboard::press_key(call, space, args).await,
        "exec" => command::exec(call, space, args).await,
        "browser_open" => browser::browser_open(call, space, args).await,
        "browser_state" => browser::browser_state(call, space, args).await,
        "browser_click" => browser::browser_click(call, space, args).await,
        "browser_type" => browser::browser_type(call, space, args).await,
        "browser_eval" => browser::browser_eval(call, space, args).await,
        "fs_read" => files::fs_read(call, space, args).await,
        "fs_write" => files::fs_write(call, space, args).await,
        "fs_list" => files::fs_list(call, space, args).await,
        "fs_copy_in" => files::fs_copy_in(call, space, args).await,
        "fs_copy_out" => files::fs_copy_out(call, space, args).await,
        _ => Err(unknown_tool()),
    }
}
