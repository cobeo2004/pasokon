//! The five window and application tools.

use crate::catalog::{Category, ToolInfo};

use super::tool::Tool;
use crate::daemon::desktop::look::{apps, windows};
use crate::daemon::desktop::manage::{arrange, launch};

const WINDOW_TYPE: &str = "type Window = { windowId: string; title: string; app: string; pid: number; x: number; y: number; width: number; height: number; focused: boolean; state: string }";

pub(super) static TOOLS: &[Tool] = &[
    Tool {
        info: ToolInfo {
            name: "list_windows",
            category: Category::Apps,
            description: "List the windows open on the desktop",
            example: "await pasokon.listWindows()",
            result: "Window[]",
            types: WINDOW_TYPE,
            schema: || schemars::schema_for!(windows::ListWindowsArgs),
        },
        run: |call, space, args| Box::pin(windows::list_windows(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "list_apps",
            category: Category::Apps,
            description: "List the installed and running desktop applications",
            example: "await pasokon.listApps()",
            result: "{ name: string; running: boolean; launchPath: string | null }[]",
            types: "",
            schema: || schemars::schema_for!(apps::ListAppsArgs),
        },
        run: |call, space, args| Box::pin(apps::list_apps(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "launch_app",
            category: Category::Apps,
            description: "Launch an application on the desktop and wait briefly for a window",
            example: "await pasokon.launchApp({ name: 'firefox' })",
            result: "{ pid: number; windows: Window[] }",
            types: WINDOW_TYPE,
            schema: || schemars::schema_for!(launch::LaunchAppArgs),
        },
        run: |call, space, args| Box::pin(launch::launch_app(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "focus_window",
            category: Category::Apps,
            description: "Focus a desktop window and return its details",
            example: "await pasokon.focusWindow({ windowId: '1:w1' })",
            result: "Window",
            types: WINDOW_TYPE,
            schema: || schemars::schema_for!(arrange::FocusWindowArgs),
        },
        run: |call, space, args| Box::pin(arrange::focus_window(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "set_window_frame",
            category: Category::Apps,
            description: "Move and resize a desktop window",
            example: "await pasokon.setWindowFrame({ windowId: '1:w1', x: 0, y: 0, width: 800, height: 600 })",
            result: "Window",
            types: WINDOW_TYPE,
            schema: || schemars::schema_for!(arrange::SetWindowFrameArgs),
        },
        run: |call, space, args| Box::pin(arrange::set_window_frame(call, space, args)),
    },
];
